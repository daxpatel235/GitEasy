import type { ReactNode } from "react";
import { ArrowDownIcon, ArrowUpIcon, ChangesIcon, CheckIcon } from "@/components/Icons";
import { Stagger } from "./OnboardingShell";

/**
 * The one concept worth a screen: where work lives, and what moves it.
 *
 * This is an explanation, not a question. There is no choice to make between
 * working "locally" or "in the cloud": Git always does both, and presenting it
 * as a preference would teach the wrong model on the first screen. So the step
 * draws the three places a file can be, left to right, with the two verbs that
 * move it between them on the arrows — the whole mental model in one picture,
 * small enough to fit any window without scrolling.
 */
export function HowItWorksStep({ onNext }: { onNext: () => void }) {
  return (
    <div className="flex flex-col">
      <Stagger>
        <h1 className="display text-[30px] font-semibold leading-tight">
          Your work lives in three places
        </h1>
        <p className="mt-3 max-w-[520px] text-[16px] leading-relaxed text-muted">
          Understand this one picture and the rest of Git stops being mysterious.
        </p>
      </Stagger>

      <Stagger delay={140} className="mt-8">
        <div className="grid grid-cols-[1fr_auto_1fr_auto_1fr] items-stretch">
          <Place
            icon={<ChangesIcon className="h-[19px] w-[19px]" />}
            tone="neutral"
            title="Your folder"
            body="The files you are editing right now."
          />
          <Arrow verb="Commit" />
          <Place
            icon={<CheckIcon className="h-[19px] w-[19px]" />}
            tone="accent"
            title="This computer"
            body="Private snapshots you can always go back to."
          />
          <Arrow verb="Push" />
          <Place
            icon={<ArrowUpIcon className="h-[19px] w-[19px]" />}
            tone="warn"
            title="GitHub"
            body="The shared copy your team sees, and your backup."
          />
        </div>
      </Stagger>

      <Stagger delay={260} className="mt-4">
        <div className="flex items-center gap-3 rounded-card border border-line-soft bg-surface/50 px-4 py-[11px] backdrop-blur-xl">
          <ArrowDownIcon className="h-[16px] w-[16px] flex-none text-muted" />
          <p className="text-[13.5px] leading-relaxed text-muted">
            <span className="font-semibold text-content">Pull</span> goes the other way: it brings
            other people&rsquo;s work from GitHub into your folder.
          </p>
        </div>
      </Stagger>

      <Stagger delay={360} className="mt-8">
        <button
          type="button"
          onClick={onNext}
          className="w-full rounded-lg bg-accent px-6 py-[13px] text-[16px] font-semibold text-accent-ink shadow-lg transition-all hover:bg-accent-hover hover:shadow-xl"
        >
          Got it
        </button>
        <p className="mt-3 text-center text-[13px] text-faint">
          Every one of these words is explained again inside the app, whenever you meet it.
        </p>
      </Stagger>
    </div>
  );
}

function Place({
  icon,
  tone,
  title,
  body,
}: {
  icon: ReactNode;
  tone: "neutral" | "accent" | "warn";
  title: string;
  body: string;
}) {
  const styles = {
    neutral: { ring: "border-line", chip: "bg-surface-alt text-muted" },
    accent: { ring: "border-accent/40", chip: "bg-accent/15 text-accent" },
    warn: { ring: "border-modified/45", chip: "bg-modified/15 text-modified" },
  }[tone];

  return (
    <div
      className={`flex flex-col items-center rounded-card border ${styles.ring} bg-surface/60 px-3 pb-4 pt-5 text-center backdrop-blur-xl`}
    >
      <span className={`grid h-11 w-11 place-items-center rounded-xl ${styles.chip}`}>{icon}</span>
      <span className="mt-3 text-[15.5px] font-semibold">{title}</span>
      <p className="mt-[5px] text-[13px] leading-snug text-muted">{body}</p>
    </div>
  );
}

/** The verb that moves work from one place to the next, on the arrow itself. */
function Arrow({ verb }: { verb: string }) {
  return (
    <div className="flex w-[74px] flex-col items-center justify-center gap-[6px] px-1">
      <span className="text-[12.5px] font-semibold text-content">{verb}</span>
      <svg viewBox="0 0 60 10" className="h-[10px] w-full text-faint" aria-hidden>
        <path d="M1 5h54" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
        <path
          d="M50 1l5 4-5 4"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    </div>
  );
}
