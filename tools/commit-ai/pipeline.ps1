# Train, export and test the commit-line models, one after another.
#
#   .\pipeline.ps1                         # round 2: 1.5B, then 0.5B
#   .\pipeline.ps1 -Sizes 0.5B             # just one
#   .\pipeline.ps1 -Round r3 -Epochs 1     # a new round, kept apart
#
# For each size: fine-tune on the GPU -> merge, trim vocabulary, GGUF, Q4_K_M
# -> accuracy test on the CPU through GitEasy's own code -> report.
#
# Safe to run again: a step whose result exists is skipped, and a fine-tune
# that was interrupted resumes from its last checkpoint. Each round has its own
# adapters, exports and results, so earlier rounds stay for comparison.
#
# Logs: work/logs/<round>-<size>-<step>.log; work/logs/pipeline.log says where
# it is. The report is work/report.md.

param(
    [string[]]$Sizes = @("1.5B", "0.5B"),
    [string]$Round = "r2",
    [double]$Epochs = 2,
    [int]$MaxLen = 1536,
    [double]$ValShare = 0.04
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$env:PYTHONUTF8 = "1"
$env:HF_HUB_DISABLE_SYMLINKS_WARNING = "1"
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
$python = ".\.venv\Scripts\python.exe"
$eval = "..\..\src-tauri\target\debug\examples\commit_eval.exe"
$cases = "work/data/cases_all_train.jsonl"
$train = "work/prompts_$($Round)_train.jsonl"
$val = "work/prompts_$($Round)_val.jsonl"
$testCases = "work/data/cases_test_labeled.jsonl"
New-Item -ItemType Directory -Force work\logs, work\results, work\adapters, work\export | Out-Null

# Keep Windows from sleeping while this runs (the display may still turn off).
Add-Type -Namespace GitEasy -Name Power -MemberDefinition @"
[System.Runtime.InteropServices.DllImport("kernel32.dll")]
public static extern uint SetThreadExecutionState(uint flags);
"@
$ES_CONTINUOUS = [uint32]"0x80000000"
$ES_SYSTEM_REQUIRED = [uint32]"0x00000001"
[GitEasy.Power]::SetThreadExecutionState($ES_CONTINUOUS -bor $ES_SYSTEM_REQUIRED) | Out-Null

function Say($text) {
    $line = "{0:HH:mm:ss}  {1}" -f (Get-Date), $text
    Write-Output $line
    # Never let the progress log stop the run (another program may hold it open).
    try { Add-Content work\logs\pipeline.log $line -ErrorAction Stop } catch { }
}

function Step($name, $log, [scriptblock]$command) {
    Say "start  $name"
    $log = Join-Path $PSScriptRoot $log
    $started = Get-Date
    $ErrorActionPreference = "Continue"
    & $command 2>&1 | ForEach-Object { "$_" } | Tee-Object -FilePath $log | Out-Null
    $code = $LASTEXITCODE
    $ErrorActionPreference = "Stop"
    $minutes = ((Get-Date) - $started).TotalMinutes
    if ($code -ne 0) {
        Say ("FAILED {0} after {1:N1} min (exit {2}) - see {3}" -f $name, $minutes, $code, $log)
        throw "$name failed"
    }
    Say ("done   {0} in {1:N1} min" -f $name, $minutes)
}

function Lines($path) {
    if (-not (Test-Path $path)) { return 0 }
    return @(Get-Content $path | Where-Object { $_.Trim() }).Count
}

try {
    Say "---- pipeline $Round : $($Sizes -join ', ')"

    # ---- Before anything: is everything there?
    $problems = @()
    if (-not (Test-Path $python)) { $problems += "no Python venv at .venv" }
    if (-not (Test-Path $cases)) { $problems += "no $cases" }
    if (-not (Test-Path $testCases)) { $problems += "no $testCases" }
    if (-not (Test-Path "$env:APPDATA\GitEasy\local-ai\engine\b13418\llama-quantize.exe")) { $problems += "the llama.cpp engine is not installed (GitEasy's local-ai folder)" }
    $gpu = & nvidia-smi --query-gpu=name,memory.used,memory.total --format=csv,noheader 2>$null
    if (-not $gpu) { $problems += "no NVIDIA GPU visible (nvidia-smi)" }
    if ($problems) { $problems | ForEach-Object { Say "CHECK  $_" }; throw "checks failed" }
    Say "check  GPU: $gpu"
    $battery = Get-CimInstance -ClassName BatteryStatus -Namespace root/wmi -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($battery -and -not $battery.PowerOnline) { Say "WARN   running on battery: plug the laptop in, or training will be slow" }

    # ---- The eval tool and the training data, built from what is on disk now.
    Step "build test tool" "work/logs/$Round-build.log" {
        cargo build --example commit_eval --manifest-path ..\..\src-tauri\Cargo.toml
    }
    Step "training data" "work/logs/$Round-data.log" {
        & $eval train-data $cases teacher/labels $train --val $val --val-share $ValShare
    }
    Say ("data   {0} training, {1} validation examples" -f (Lines $train), (Lines $val))
    if ((Lines $train) -lt 500) { throw "too few training examples - are the label files in teacher/labels?" }

    foreach ($size in $Sizes) {
        $tag = $size.ToLower()
        $base = "Qwen/Qwen2.5-Coder-$size-Instruct"
        $adapter = "work/adapters/$Round-coder-$tag"
        $export = "work/export/$Round-coder-$tag"
        $gguf = "$export/model-q4_k_m.gguf"
        $results = "work/results/tuned-$Round-$tag.jsonl"

        try {
            if (Test-Path "$adapter/adapter_model.safetensors") {
                Say "skip   $size fine-tune (done; delete $adapter to train again)"
            } else {
                Step "$size fine-tune" "work/logs/$Round-$tag-finetune.log" {
                    & $python finetune.py --base $base --train $train --val $val --out $adapter --epochs $Epochs --max-len $MaxLen
                }
            }

            if (Test-Path $gguf) {
                Say "skip   $size export (done)"
            } else {
                Step "$size export" "work/logs/$Round-$tag-export.log" {
                    & $python export.py --base $base --adapter $adapter --out $export --corpus $train $val
                }
            }

            if ((Lines $results) -ge (Lines $testCases)) {
                Say "skip   $size accuracy test (done)"
            } else {
                Step "$size accuracy test" "work/logs/$Round-$tag-eval.log" {
                    & $eval run $testCases $results --labels teacher/labels --style tuned --model $gguf
                }
            }

            $file = Get-Item $gguf
            $hash = (Get-FileHash $gguf -Algorithm SHA256).Hash.ToLower()
            Say ("model  {0}: {1:N2} GiB ({2} bytes), sha256 {3}" -f $size, ($file.Length / 1GB), $file.Length, $hash)
        } catch {
            Say "skipping the rest of $size ($_)"
        }

        Step "report" "work/logs/$Round-report.log" {
            & $python score.py (Get-ChildItem work/results/*.jsonl | ForEach-Object { $_.FullName }) --out work/report.md
        }
    }
    Say "pipeline finished - work/report.md"
} catch {
    Say "pipeline stopped: $_"
    exit 1
} finally {
    [GitEasy.Power]::SetThreadExecutionState($ES_CONTINUOUS) | Out-Null
}
