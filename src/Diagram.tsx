import { useEffect, useRef, useState } from "react";
import { fitZoom, frameDoc } from "./diagramFrame";
import next400 from "@fontsource/atkinson-hyperlegible-next/files/atkinson-hyperlegible-next-latin-400-normal.woff2?inline";
import next400i from "@fontsource/atkinson-hyperlegible-next/files/atkinson-hyperlegible-next-latin-400-italic.woff2?inline";
import next600 from "@fontsource/atkinson-hyperlegible-next/files/atkinson-hyperlegible-next-latin-600-normal.woff2?inline";
import next700 from "@fontsource/atkinson-hyperlegible-next/files/atkinson-hyperlegible-next-latin-700-normal.woff2?inline";
import mono400 from "@fontsource/atkinson-hyperlegible-mono/files/atkinson-hyperlegible-mono-latin-400-normal.woff2?inline";

// The skin's faces as `data:` URLs: the frame loads nothing, so diagrams look the same on every OS.
const face = (family: string, src: string, weight: number, style = "normal") =>
  `@font-face{font-family:"${family}";src:url(${src}) format("woff2");font-weight:${weight};font-style:${style}}`;
const FONTS = [
  face("Atkinson Hyperlegible Next", next400, 400),
  face("Atkinson Hyperlegible Next", next400i, 400, "italic"),
  face("Atkinson Hyperlegible Next", next600, 600),
  face("Atkinson Hyperlegible Next", next700, 700),
  face("Atkinson Hyperlegible Mono", mono400, 400),
].join("");
const ZOOMS = [0.5, 0.75, 1, 1.25, 1.5, 2];

export function Diagram({ html, reason, before }: { html: string | null; reason: string | null; before: string | null }) {
  const [picked, setPicked] = useState<number | null>(null);
  const [fit, setFit] = useState(1);
  const [compare, setCompare] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const off = () => document.fullscreenElement || setCompare(false);
    document.addEventListener("fullscreenchange", off);
    return () => document.removeEventListener("fullscreenchange", off);
  }, []);
  useEffect(() => {
    if (html === null) return;
    const seen = new ResizeObserver(([e]) => {
      const full = document.fullscreenElement === box.current;
      const width = compare ? (e.contentRect.width - 12) / 2 : e.contentRect.width;
      setFit(fitZoom(html, width - 2, full ? e.contentRect.height - 80 : Infinity, full ? 2 : 1));
    });
    seen.observe(box.current!);
    return () => seen.disconnect();
  }, [html, compare]);
  if (html === null) {
    return <div className="diagram none">No diagram{reason ? `: ${reason}` : ""}</div>;
  }
  const z = picked ?? fit;
  const smaller = ZOOMS.filter((s) => s < z).at(-1);
  const larger = ZOOMS.find((s) => s > z);
  const frame = (body: string, title: string) => (
    <iframe
      // Remounted per zoom: WebKitGTK drops a new srcDoc that arrives while the last one loads.
      key={z}
      sandbox=""
      srcDoc={frameDoc(body, z, FONTS)}
      title={title}
      style={{ height: `${Math.round(640 * z)}px` }}
    />
  );
  return (
    <div className="diagram" ref={box}>
      <div className="diagram-tools">
        <button onClick={() => setPicked(smaller!)} disabled={!smaller} aria-label="Zoom out">
          −
        </button>
        <button className="linkbtn muted" onClick={() => setPicked(null)} title="Fit the whole diagram" aria-label={`Zoom ${Math.round(z * 100)}%, fit the whole diagram`}>
          {Math.round(z * 100)}%
        </button>
        <button onClick={() => setPicked(larger!)} disabled={!larger} aria-label="Zoom in">
          +
        </button>
        <button
          onClick={() => (document.fullscreenElement ? document.exitFullscreen() : box.current?.requestFullscreen())}
        >
          Fullscreen
        </button>
        {before !== null && (
          <button
            aria-pressed={compare}
            onClick={() => {
              if (compare) return document.exitFullscreen();
              setCompare(true);
              if (!document.fullscreenElement) box.current?.requestFullscreen();
            }}
          >
            {compare ? "Stop comparing" : "Compare with current"}
          </button>
        )}
      </div>
      {compare && before !== null ? (
        <div className="diagram-compare">
          <figure>
            <figcaption className="muted">Current</figcaption>
            {frame(before, "Section diagram before this PR")}
          </figure>
          <figure>
            <figcaption className="muted">With this PR</figcaption>
            {frame(html, "Section diagram")}
          </figure>
        </div>
      ) : (
        frame(html, "Section diagram")
      )}
    </div>
  );
}
