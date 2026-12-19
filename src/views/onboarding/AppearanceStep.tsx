import type { ReactNode } from "react";
import { CheckIcon, MoonIcon, SunIcon } from "@/components/Icons";
import { useTheme } from "@/theme/ThemeProvider";
import { getPalette, PALETTES, type Mode, type Palette } from "@/theme/palettes";
import { FONT_PAIRS } from "@/theme/fonts";
import { Stagger } from "./OnboardingShell";

/**
 * Low-stakes and immediate: every choice applies to the surrounding screen as
 * it is made, so the user learns the app responds to them before they have
 * committed to anything.
 *
 * Three sections, each laid out the same way — a label above, the choices in
 * an even grid below — so the screen reads top to bottom in one pass.
 */
export function AppearanceStep({ onNext }: { onNext: () => void }) {
  const { mode, palette, fontPair, setMode, setPalette, setFontPair } = useTheme();

  // Onboarding shows a curated six; the full set lives in Settings.
  const featured = PALETTES.slice(0, 6);
  const fonts = FONT_PAIRS.slice(0, 4);
  const current = getPalette(palette);

  return (
    <div className="flex flex-col">
      <Stagger>
        <h1 className="display text-[30px] font-semibold leading-tight short:text-[26px]">Make it yours</h1>
        <p className="mt-3 text-[16px] text-muted short:mt-2 short:text-[15px]">
          Pick a look. It changes as you choose, and Settings can change it any time.
        </p>
      </Stagger>

      <Stagger delay={120} className="mt-7 short:mt-4">
        <Section label="Light or dark">
          <div className="grid grid-cols-2 gap-[10px]">
            {(["light", "dark"] as Mode[]).map((m) => (
              <ModeCard
                key={m}
                mode={m}
                palette={current}
                selected={mode === m}
                onSelect={() => setMode(m)}
              />
            ))}
          </div>
        </Section>
      </Stagger>

      <Stagger delay={200} className="mt-6 short:mt-4">
        <Section label="Colour">
          <div className="grid grid-cols-6 gap-[10px]">
            {featured.map((p) => (
              <ThemeSwatch
                key={p.id}
                palette={p}
                mode={mode}
                selected={palette === p.id}
                onSelect={() => setPalette(p.id)}
              />
            ))}
          </div>
        </Section>
      </Stagger>

      <Stagger delay={280} className="mt-6 short:mt-4">
        <Section label="Text style">
          <div className="grid grid-cols-4 gap-[10px]">
            {fonts.map((f) => {
              const active = fontPair === f.id;
              return (
                <button
                  key={f.id}
                  type="button"
                  onClick={() => setFontPair(f.id)}
                  aria-pressed={active}
                  className={`relative rounded-card border px-3 py-[10px] text-center transition-colors short:py-[6px] ${
                    active
                      ? "border-accent bg-accent/10"
                      : "border-line bg-surface/60 hover:bg-surface"
                  }`}
                >
                  <div className="text-[19px] font-semibold short:text-[16px]" style={{ fontFamily: f.ui }}>
                    Aa
                  </div>
                  <div className="mt-[2px] truncate text-[12.5px] text-muted">{f.name}</div>
                  {active && <SelectedMark />}
                </button>
              );
            })}
          </div>
        </Section>
      </Stagger>

      <Stagger delay={360} className="mt-7 short:mt-5">
        <button
          type="button"
          onClick={onNext}
          className="w-full rounded-lg bg-accent px-6 py-[13px] short:py-[11px] text-[16px] font-semibold text-accent-ink shadow-lg transition-all hover:bg-accent-hover hover:shadow-xl"
        >
          Looks good
        </button>
      </Stagger>
    </div>
  );
}

function Section({ label, children }: { label: string; children: ReactNode }) {
  return (
    <section>
      <h2 className="mb-[10px] short:mb-[7px] text-[12.5px] font-semibold uppercase tracking-[0.08em] text-faint">
        {label}
      </h2>
      {children}
    </section>
  );
}

function SelectedMark() {
  return (
    <span className="absolute right-[6px] top-[6px] grid h-[18px] w-[18px] place-items-center rounded-full bg-accent text-accent-ink">
      <CheckIcon className="h-[11px] w-[11px]" />
    </span>
  );
}

/** Light or Dark, shown as a little window in the chosen colour. */
function ModeCard({
  mode,
  palette,
  selected,
  onSelect,
}: {
  mode: Mode;
  palette: Palette;
  selected: boolean;
  onSelect: () => void;
}) {
  const t = palette[mode];
  const Icon = mode === "light" ? SunIcon : MoonIcon;

  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      className={`relative flex items-center gap-3 rounded-card border p-[10px] text-left transition-all short:p-[7px] ${
        selected ? "border-accent ring-2 ring-accent/30" : "border-line hover:border-faint"
      }`}
      style={{ background: `rgb(${t.surface})` }}
    >
      {/* A miniature window: a sidebar, a heading and a button. */}
      <span
        className="flex h-[46px] w-[72px] flex-none overflow-hidden rounded-[6px] border short:h-[34px] short:w-[60px]"
        style={{ background: `rgb(${t.ground})`, borderColor: `rgb(${t.border})` }}
      >
        <span className="h-full w-[18px]" style={{ background: `rgb(${t["surface-alt"] ?? t.surface})` }} />
        <span className="flex flex-1 flex-col gap-[5px] p-[6px]">
          <span className="h-[5px] w-[70%] rounded-full" style={{ background: `rgb(${t["text-faint"]})` }} />
          <span className="h-[5px] w-[45%] rounded-full" style={{ background: `rgb(${t["text-faint"]})` }} />
          <span className="mt-auto h-[7px] w-[55%] rounded-[3px]" style={{ background: `rgb(${t.accent})` }} />
        </span>
      </span>

      <span className="flex items-center gap-2 text-[15px] font-semibold" style={{ color: `rgb(${t.text})` }}>
        <Icon className="h-[16px] w-[16px]" />
        {mode === "light" ? "Light" : "Dark"}
      </span>

      {selected && <SelectedMark />}
    </button>
  );
}

function ThemeSwatch({
  palette,
  mode,
  selected,
  onSelect,
}: {
  palette: Palette;
  mode: Mode;
  selected: boolean;
  onSelect: () => void;
}) {
  const t = palette[mode];

  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      title={palette.name}
      className={`group relative overflow-hidden rounded-card border transition-all ${
        selected ? "border-accent ring-2 ring-accent/30" : "border-line hover:border-faint"
      }`}
    >
      {/* Miniature of the app in this theme: ground, surface bar, accent bar. */}
      <span className="block h-[50px] w-full short:h-[36px]" style={{ background: `rgb(${t.ground})` }}>
        <span
          className="mx-[9px] mt-[10px] short:mt-[6px] flex h-[13px] items-center rounded-[3px] px-[4px]"
          style={{ background: `rgb(${t.surface})` }}
        >
          <span className="h-[5px] w-[5px] rounded-full" style={{ background: `rgb(${t["text-faint"]})` }} />
        </span>
        <span
          className="ml-[9px] mt-[7px] short:mt-[5px] block h-[9px] w-[42%] rounded-[3px]"
          style={{ background: `rgb(${t.accent})` }}
        />
      </span>

      <span
        className="block truncate border-t px-2 py-[6px] text-[12px] font-medium"
        style={{
          background: `rgb(${t.surface})`,
          borderColor: `rgb(${t.border})`,
          color: `rgb(${t.text})`,
        }}
      >
        {palette.name}
      </span>

      {selected && <SelectedMark />}
    </button>
  );
}
