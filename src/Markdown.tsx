import { useState, type MouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { marked } from "marked";
import DOMPurify from "dompurify";

// Review text is agent output built from PR content: untrusted. Rendered Markdown always
// goes through the sanitizer; no raw HTML, images or forms survive it.
const PURIFY = {
  FORBID_TAGS: ["img", "style", "form", "input", "button", "iframe", "svg", "math"],
  FORBID_ATTR: ["style", "class", "id"],
};

function html(text: string, inline: boolean): string {
  const raw = inline ? marked.parseInline(text, { async: false }) : marked.parse(text, { async: false });
  return DOMPurify.sanitize(raw, PURIFY);
}

/** Sanitized Markdown: a block (paragraphs, lists, code) or, with `inline`, one line. */
export function Md({ text, inline, className }: { text: string; inline?: boolean; className?: string }) {
  const [error, setError] = useState<string | null>(null);
  // Links never navigate the app's window: the click goes to Rust, which opens only http(s) outside.
  const openLink = (e: MouseEvent) => {
    const a = (e.target as HTMLElement).closest("a");
    if (!a) return;
    e.preventDefault();
    setError(null);
    invoke("open_url", { url: a.getAttribute("href") ?? "" }).catch((err) => setError(String(err)));
  };
  const Tag = inline ? "span" : "div";
  return (
    <>
      <Tag className={className ? `md ${className}` : "md"} onClick={openLink} dangerouslySetInnerHTML={{ __html: html(text, !!inline) }} />
      {error && (
        <span role="alert" className="muted">
          {" "}
          {error}
        </span>
      )}
    </>
  );
}
