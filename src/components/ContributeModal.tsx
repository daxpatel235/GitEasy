import { useEffect, useState } from "react";
import { Button } from "./Button";
import { Modal } from "./ui/Modal";
import { TextArea, TextField } from "./ui/Field";
import { Explain } from "./Explain";
import { CheckIcon, ExternalLinkIcon, ForkIcon, PullRequestIcon, WarningIcon } from "./Icons";
import { toAppError } from "@/services";
import type { AppError } from "@/types/git";
import type { ContributionPlan, ContributionResult } from "@/types/github";

interface ContributeModalProps {
  /** Where the commits would go, and whether a fork is needed. Changes nothing. */
  loadPlan: () => Promise<ContributionPlan>;
  send: (branch: string, title: string, body: string) => Promise<ContributionResult>;
  /** Called once the pull request exists, with the project as it now stands. */
  onSent: (result: ContributionResult) => void;
  onOpenUrl: (url: string) => void;
  onOpenChanges: () => void;
  onCancel: () => void;
}

/**
 * Send this branch's commits to the project as a pull request.
 *
 * One dialog for both cases people meet: their own project (a branch is pushed
 * there) and someone else's (their own copy, a fork, is made if needed and the
 * branch goes there). The dialog says which will happen before anything does,
 * because both are public.
 */
export function ContributeModal({
  loadPlan,
  send,
  onSent,
  onOpenUrl,
  onOpenChanges,
  onCancel,
}: ContributeModalProps) {
  const [plan, setPlan] = useState<ContributionPlan | null>(null);
  const [planError, setPlanError] = useState<AppError | null>(null);
  const [branch, setBranch] = useState("");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ContributionResult | null>(null);

  useEffect(() => {
    let live = true;
    loadPlan()
      .then((found) => {
        if (!live) return;
        setPlan(found);
        setBranch(found.suggestedBranch);
        setTitle(found.suggestedTitle);
      })
      .catch((failure) => {
        if (live) setPlanError(toAppError(failure));
      });
    return () => {
      live = false;
    };
  }, [loadPlan]);

  async function run() {
    setSending(true);
    setError(null);
    try {
      const sent = await send(branch.trim(), title.trim(), body.trim());
      setResult(sent);
      onSent(sent);
    } catch (failure) {
      setError(toAppError(failure).message);
    } finally {
      setSending(false);
    }
  }

  if (result) {
    return (
      <Modal
        title={`Pull request #${result.number} is open`}
        icon={<CheckIcon className="h-6 w-6" />}
        tone="success"
        onClose={onCancel}
        width="md"
        subtitle={
          result.forked
            ? `Your commits are on your copy, on the branch ${result.branch}. The project's owner can now review them and take them in.`
            : `Your commits are on the branch ${result.branch}. Anyone on the project can now review them and merge them in.`
        }
        footer={
          <>
            <Button onClick={onCancel} className="flex-1">
              Close
            </Button>
            <Button variant="primary" className="flex-1" onClick={() => onOpenUrl(result.url)}>
              <ExternalLinkIcon className="h-[15px] w-[15px]" />
              See it on GitHub
            </Button>
          </>
        }
      >
        <p className="text-[12.5px] leading-relaxed text-muted">
          More commits on {result.branch} join the same pull request when you push them.
        </p>
      </Modal>
    );
  }

  const nothingToSend = plan !== null && plan.commits === 0;
  const ready =
    plan !== null &&
    !nothingToSend &&
    title.trim().length > 0 &&
    (!plan.needsBranch || branch.trim().length > 0);

  return (
    <Modal
      title={plan ? `Send your changes to ${plan.target}` : "Send your changes"}
      icon={<PullRequestIcon className="h-6 w-6" />}
      tone="warn"
      busy={sending}
      onClose={onCancel}
      width="md"
      subtitle={
        <>
          Your commits go to GitHub and a pull request asks for them to be added to the project.
          Everyone who can see the project will see it. <Explain term="pullRequest" />
        </>
      }
      footer={
        <>
          <Button onClick={onCancel} disabled={sending} className="flex-1">
            Cancel
          </Button>
          <Button
            variant="danger"
            className="flex-1"
            disabled={!ready || sending}
            onClick={() => void run()}
          >
            {sending ? "Sending…" : "Send pull request"}
          </Button>
        </>
      }
    >
      {planError ? (
        <p className="rounded-lg border border-deleted/40 bg-deleted/10 px-3 py-[10px] text-[13px] leading-relaxed text-deleted">
          {planError.message}
        </p>
      ) : !plan ? (
        <p className="rounded-lg border border-line px-3 py-4 text-[13px] text-muted">
          Checking what your account can do on GitHub…
        </p>
      ) : (
        <div className="flex flex-col gap-4">
          <HowItGoes plan={plan} />

          {plan.uncommitted > 0 && (
            <div className="flex items-start gap-2 rounded-lg border border-modified/40 bg-modified/10 px-3 py-[10px] text-[13px] leading-relaxed">
              <WarningIcon className="mt-[2px] h-[15px] w-[15px] flex-none text-modified" />
              <span>
                {plan.uncommitted} file{plan.uncommitted === 1 ? " is" : "s are"} changed but not
                committed, so {plan.uncommitted === 1 ? "it" : "they"} will not be sent.{" "}
                <button
                  type="button"
                  onClick={onOpenChanges}
                  className="font-medium text-accent hover:underline"
                >
                  Commit {plan.uncommitted === 1 ? "it" : "them"} first
                </button>
              </span>
            </div>
          )}

          {nothingToSend ? (
            <p className="text-[13px] leading-relaxed text-muted">
              There is nothing to send yet: {plan.target} already has every commit on{" "}
              {plan.currentBranch}. Commit your changes, then come back here.
            </p>
          ) : (
            <>
              <p className="text-[13px] text-muted">
                {plan.commits} commit{plan.commits === 1 ? "" : "s"} will be sent
                {plan.needsBranch ? "" : `, from your branch ${plan.currentBranch}`}.
              </p>

              {plan.needsBranch && (
                <TextField
                  label="Name for your branch"
                  value={branch}
                  onChange={setBranch}
                  mono
                  disabled={sending}
                  hint={`Your commits move to this new branch, so ${plan.baseBranch} stays the same as the project's.`}
                />
              )}

              <TextField
                label="Title"
                value={title}
                onChange={setTitle}
                disabled={sending}
                hint="One line saying what the change does. The owner reads this first."
              />

              <TextArea
                label="Description (optional)"
                value={body}
                onChange={setBody}
                rows={3}
                placeholder="Why the change is needed, and anything the reviewer should try."
              />
            </>
          )}

          {error && (
            <p className="rounded-lg border border-deleted/40 bg-deleted/10 px-3 py-[10px] text-[13px] leading-relaxed text-deleted">
              {error}
            </p>
          )}
        </div>
      )}
    </Modal>
  );
}

/** One sentence on where the commits go, in the person's terms. */
function HowItGoes({ plan }: { plan: ContributionPlan }) {
  const direct = plan.canPush && !plan.fork;
  return (
    <div className="flex items-start gap-3 rounded-lg border border-line bg-surface-alt px-3 py-[10px] text-[13px] leading-relaxed">
      <span className="mt-[2px] flex-none text-muted">
        {direct ? (
          <PullRequestIcon className="h-[15px] w-[15px]" />
        ) : (
          <ForkIcon className="h-[15px] w-[15px]" />
        )}
      </span>
      <span>
        {direct ? (
          <>
            Your account <strong>{plan.login}</strong> can change {plan.target}, so your commits go
            on {plan.needsBranch ? "a new branch" : <span className="font-mono">{plan.currentBranch}</span>}{" "}
            there and the pull request asks to merge it into{" "}
            <span className="font-mono">{plan.baseBranch}</span>.
          </>
        ) : plan.fork ? (
          <>
            Your commits go to your copy, <strong>{plan.fork}</strong>, and the pull request asks
            the owner of {plan.target} to take them into{" "}
            <span className="font-mono">{plan.baseBranch}</span>.
          </>
        ) : (
          <>
            Your account <strong>{plan.login}</strong> cannot change {plan.target} directly, so
            GitEasy first makes your own copy of it on GitHub (a fork). Your commits go there, and
            the pull request asks the owner to take them into{" "}
            <span className="font-mono">{plan.baseBranch}</span>.
          </>
        )}
      </span>
    </div>
  );
}
