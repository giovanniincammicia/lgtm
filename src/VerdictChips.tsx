// The verdict line's chips and marks, kept apart so the Overview can share them (#111, #112).
import { IMPACT, type Impact, type VerdictChip } from "./verdict";

/** The GitHub mark: "this comes from GitHub", not from the Review. */
export function GhMark() {
  return (
    <svg className="ghmark" viewBox="0 0 16 16" aria-hidden>
      <path d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z" />
    </svg>
  );
}

/** One chip of the verdict line. */
export function VerdictChipView({ c }: { c: VerdictChip }) {
  switch (c.kind) {
    case "github":
      return (
        <span className="chip ghchip" title={c.title}>
          <GhMark />
          <span className="sr-only">On GitHub: </span>
          <span className="ell">{c.label}</span>
        </span>
      );
    case "reviewing":
      return (
        <span className="spin" role="img" aria-label={c.name} title={c.title}>
          <svg viewBox="0 0 16 16" aria-hidden>
            <circle cx="8" cy="8" r="6" />
          </svg>
        </span>
      );
    case "impact":
      return <ImpactChip impact={c.impact!} title={c.title} quiet={c.quiet} />;
    case "mustfix":
      return (
        <span className={c.quiet ? "chip mfx quiet" : "chip mfx"} title={c.title} aria-label={c.name} role="img">
          {c.label}
        </span>
      );
    case "ci":
      // tabIndex: the native tooltip is the only place the words show, so it can be reached by keyboard.
      return (
        <span className="chip cifail" role="img" aria-label={c.name} title={c.title} tabIndex={0}>
          <GhMark />
          <svg className="x" viewBox="0 0 16 16" aria-hidden>
            <path d="M4 4l8 8M12 4l-8 8" />
          </svg>
        </span>
      );
    default:
      return (
        <span className={c.kind === "queued" ? "chip state" : "chip state warn-ink"} title={c.title}>
          <span className="ell">{c.label}</span>
        </span>
      );
  }
}

/** Impact as words with a coloured mark, so it never relies on colour alone. `quiet`: a Stale verdict. */
export function ImpactChip({ impact, title, quiet }: { impact: Impact; title?: string; quiet?: boolean }) {
  return (
    <span className={quiet ? "chip ichip quiet" : "chip ichip"} title={title}>
      <i className={`imark impact-${impact}`} aria-hidden />
      <span className="ell">{IMPACT[impact]}</span>
    </span>
  );
}
