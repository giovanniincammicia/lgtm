import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Toaster } from "./toast";
import "@fontsource/atkinson-hyperlegible-next/400.css";
import "@fontsource/atkinson-hyperlegible-next/500.css";
import "@fontsource/atkinson-hyperlegible-next/700.css";
import "@fontsource/atkinson-hyperlegible-mono/400.css";
import "./styles.css";

const root = document.getElementById("root")!;
// Release builds have no DevTools: show a render error instead of a blank window.
createRoot(root, {
  onUncaughtError: (error, info) => {
    const pre = document.createElement("pre");
    pre.className = "pad";
    pre.style.whiteSpace = "pre-wrap";
    pre.textContent = `lgtm hit an error. Restart the app; a screenshot of this helps fix it.\n\n${error instanceof Error ? error.stack ?? error.message : String(error)}\n${info.componentStack ?? ""}`;
    root.replaceChildren(pre);
    console.error(error);
  },
}).render(
  <StrictMode>
    <App />
    <Toaster />
  </StrictMode>,
);
