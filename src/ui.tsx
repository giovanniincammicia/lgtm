import { createContext, useContext, useEffect, useId, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactElement, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { Menu } from "@base-ui/react/menu";
import { Dialog } from "@base-ui/react/dialog";
import { Select as BaseSelect } from "@base-ui/react/select";
import { Switch } from "@base-ui/react/switch";
import { Tabs } from "@base-ui/react/tabs";
import { Tooltip } from "@base-ui/react/tooltip";
import { useCommands } from "./commands";

// Base UI links no description, so the text also sits in a hidden span the trigger points at.
export function Tip({
  text,
  body,
  side = "top",
  children,
}: {
  text: string;
  body?: ReactNode;
  side?: "top" | "right" | "bottom";
  children: ReactElement<{ "aria-label"?: string }>;
}) {
  const id = useId();
  const describe = !!text && children.props["aria-label"] !== text;
  return (
    <Tooltip.Root disabled={!text}>
      <Tooltip.Trigger delay={0} render={children} aria-describedby={describe ? id : undefined} />
      {describe && (
        <span id={id} className="sr-only">
          {text}
        </span>
      )}
      <Tooltip.Portal>
        <Tooltip.Positioner className="tip-pos" side={side} sideOffset={6}>
          <Tooltip.Popup className="tip" aria-hidden>
            {body ?? text}
          </Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

export function More({ label, trigger = "⋯", children }: { label: string; trigger?: ReactNode; children: ReactNode }) {
  return (
    <Menu.Root>
      <Menu.Trigger className="icon" aria-label={label}>
        {trigger}
      </Menu.Trigger>
      <Popup align="end">{children}</Popup>
    </Menu.Root>
  );
}

function Popup({ align, side, children }: { align?: "start" | "end"; side?: "right"; children: ReactNode }) {
  return (
    <Menu.Portal>
      <Menu.Positioner className="menu-pos" align={align} side={side} sideOffset={4}>
        <Menu.Popup className="menu">{children}</Menu.Popup>
      </Menu.Positioner>
    </Menu.Portal>
  );
}

export function Item(props: { onClick: () => void; danger?: boolean; disabled?: boolean; title?: string; children: ReactNode }) {
  return (
    <Menu.Item className={props.danger ? "menu-item danger" : "menu-item"} onClick={props.onClick} disabled={props.disabled} title={props.title}>
      {props.children}
    </Menu.Item>
  );
}

export function Choice<V>(props: {
  label: string;
  className: string;
  trigger: ReactNode;
  value: V;
  options: { value: V; label: ReactNode; disabled?: boolean }[];
  onPick: (v: V) => void;
}) {
  return (
    <Menu.Root>
      <Menu.Trigger className={props.className} aria-label={props.label} title={props.label}>
        {props.trigger}
      </Menu.Trigger>
      <Popup align="end">
        <Radios {...props} />
      </Popup>
    </Menu.Root>
  );
}

export function MenuGroup({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Menu.Group>
      <Menu.GroupLabel className="menu-cap">{label}</Menu.GroupLabel>
      {children}
    </Menu.Group>
  );
}

export const Sep = () => <Menu.Separator className="menu-sep" />;

export function Sub<V>(props: {
  label: string;
  value: V;
  options: { value: V; label: ReactNode; disabled?: boolean }[];
  onPick: (v: V) => void;
}) {
  return (
    <Menu.SubmenuRoot>
      <Menu.SubmenuTrigger className="menu-item">
        {props.label}
        <span aria-hidden className="menu-caret">
          ›
        </span>
      </Menu.SubmenuTrigger>
      <Popup side="right">
        <Radios {...props} />
      </Popup>
    </Menu.SubmenuRoot>
  );
}

export function Radios<V>({ value, options, onPick }: { value: V; options: { value: V; label: ReactNode; disabled?: boolean }[]; onPick: (v: V) => void }) {
  return (
    <Menu.RadioGroup value={value} onValueChange={(v) => v !== value && onPick(v as V)}>
      {options.map((o, i) => (
        <Menu.RadioItem key={i} value={o.value} disabled={o.disabled} className="menu-item" closeOnClick>
          <span className="menu-check">
            <Menu.RadioItemIndicator>✓</Menu.RadioItemIndicator>
          </span>
          {o.label}
        </Menu.RadioItem>
      ))}
    </Menu.RadioGroup>
  );
}

// The page shortcuts skip a native select but not this one, so the keys that are both a shortcut
// and a way to use the menu stop here. Escape must pass: Base UI listens for it on the document.
const keepKeys = (e: KeyboardEvent) => {
  if (e.key.length === 1 || e.key === "ArrowLeft" || e.key === "ArrowRight") e.stopPropagation();
};

export function Select<V extends string>(props: {
  id?: string;
  label?: string;
  value: V;
  options: { value: V; label: string; about?: string; icon?: IconName }[];
  onPick: (v: V) => void;
}) {
  const { value, options } = props;
  const current = options.find((o) => o.value === value);
  return (
    <BaseSelect.Root id={props.id} items={options} value={value} onValueChange={(v) => v !== null && v !== value && props.onPick(v)}>
      <BaseSelect.Trigger className="select" aria-label={props.label} onKeyDown={keepKeys}>
        {current?.icon && <Icon name={current.icon} />}
        <BaseSelect.Value className="select-value" />
        <Icon name="down" />
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner className="menu-pos" align="end" sideOffset={4} alignItemWithTrigger={false}>
          <BaseSelect.Popup className="menu select-menu" onKeyDown={keepKeys}>
            {options.map((o) => (
              <BaseSelect.Item key={o.value} value={o.value} label={o.label} className="menu-item">
                {o.icon && <Icon name={o.icon} />}
                <span className="grow">
                  <BaseSelect.ItemText>{o.label}</BaseSelect.ItemText>
                  {o.about && <small>{o.about}</small>}
                </span>
                <span className="menu-check">
                  <BaseSelect.ItemIndicator>✓</BaseSelect.ItemIndicator>
                </span>
              </BaseSelect.Item>
            ))}
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}

export function Modal(props: { open: boolean; onClose: () => void; title: ReactNode; error?: string | null; focus?: RefObject<HTMLElement | null>; children: ReactNode }) {
  const { open, onClose, title, children } = props;
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="backdrop" />
        <Dialog.Popup className="dialog" initialFocus={props.focus}>
          <Dialog.Title>{title}</Dialog.Title>
          {props.error && <p role="alert">{props.error}</p>}
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

export function Toggle(props: { on: boolean; onChange: (on: boolean) => void; label: string; name?: string; title?: string }) {
  return (
    <label className="switch-wrap" title={props.title}>
      <span className="muted small" aria-hidden={!!props.name}>
        {props.label}
      </span>
      <Switch.Root className="switch" checked={props.on} onCheckedChange={props.onChange} aria-label={props.name ?? props.label}>
        <Switch.Thumb className="thumb" />
      </Switch.Root>
    </label>
  );
}

export function Seg<V extends string>(props: { label: string; value: V; onChange: (v: V) => void; tabs: [V, string, ReactNode][] }) {
  return (
    <Tabs.Root value={props.value} onValueChange={(v) => props.onChange(v as V)} className="stack-s">
      <Tabs.List className="seg-tabs" aria-label={props.label}>
        {props.tabs.map(([v, text]) => (
          <Tabs.Tab key={v} value={v}>
            {text}
          </Tabs.Tab>
        ))}
      </Tabs.List>
      {props.tabs.map(([v, , panel]) => (
        <Tabs.Panel key={v} value={v}>
          {panel}
        </Tabs.Panel>
      ))}
    </Tabs.Root>
  );
}

export function Field({ label, hint, note, htmlFor, children }: { label: string; hint?: ReactNode; note?: ReactNode; htmlFor?: string; children: ReactNode }) {
  return (
    <div className="field">
      <div>
        {htmlFor ? (
          <label className="field-label" htmlFor={htmlFor}>
            {label}
          </label>
        ) : (
          <div className="field-label">{label}</div>
        )}
        {(hint || note) && (
          <div className="muted small">
            {hint}
            {note}
          </div>
        )}
      </div>
      <div className="field-control">{children}</div>
    </div>
  );
}

export const TopSlot = createContext<HTMLElement | null>(null);
export const TopTools = createContext<HTMLElement | null>(null);

export function TopRefresh({ busy, onClick, title }: { busy: boolean; onClick: () => void; title: string }) {
  const tools = useContext(TopTools);
  if (!tools) return null;
  return createPortal(
    <button className={busy ? "icon-btn refresh busy" : "icon-btn refresh"} onClick={onClick} title={busy ? "Updating…" : title} aria-label={busy ? "Updating" : "Refresh"} aria-busy={busy}>
      <Icon name="refresh" />
    </button>,
    tools,
  );
}

export function ProjectSwitch<V>(props: { title?: string; value: V; options: { value: V; label: string; count?: number }[]; onPick: (v: V) => void }) {
  const slot = useContext(TopSlot);
  if (!slot || !props.options.length) return null;
  const current = props.options.find((o) => o.value === props.value) ?? props.options[0];
  return createPortal(
    <Menu.Root>
      <Menu.Trigger className="switcher" aria-label={`Project: ${current.label}`} title={props.title}>
        {current.label} <span aria-hidden>▾</span>
      </Menu.Trigger>
      <Popup align="start">
        <Radios
          value={current.value}
          onPick={props.onPick}
          options={props.options.map((o) => ({
            value: o.value,
            label: (
              <>
                <span className="grow">{o.label}</span>
                {!!o.count && (
                  <span className="count" title="Needs my review">
                    {o.count}
                  </span>
                )}
              </>
            ),
          }))}
        />
      </Popup>
    </Menu.Root>,
    slot,
  );
}

/** Sets the grid's `--{name}` width, which the grid's columns read. */
export function Resizer({ name, edge, min = 160, max = 800 }: { name: string; edge: "left" | "right"; min?: number; max?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const grid = () => ref.current?.parentElement;
  // Measured, not read from `--{name}`: its default may be a clamp().
  const width = () => {
    const [box, bar] = [grid()!.getBoundingClientRect(), ref.current!.getBoundingClientRect()];
    return edge === "left" ? bar.left + 3 - box.left : box.right - bar.right + 3;
  };
  const set = (w: number) => {
    const px = `${Math.round(Math.max(min, Math.min(max, w)))}px`;
    grid()?.style.setProperty(`--${name}`, px);
    try {
      localStorage.setItem(`width:${name}`, px);
    } catch {}
  };
  useEffect(() => {
    try {
      const px = localStorage.getItem(`width:${name}`);
      if (px) grid()?.style.setProperty(`--${name}`, px);
    } catch {}
  }, [name]);
  const sign = edge === "left" ? 1 : -1;
  const down = (e: PointerEvent) => {
    const x0 = e.clientX;
    const w0 = width();
    const move = (m: globalThis.PointerEvent) => set(w0 + sign * (m.clientX - x0));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      document.body.classList.remove("resizing");
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    document.body.classList.add("resizing");
    e.preventDefault();
  };
  const key = (e: KeyboardEvent) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    set(width() + sign * (e.key === "ArrowRight" ? 16 : -16));
    e.preventDefault();
  };
  return (
    <div
      ref={ref}
      className="resizer"
      style={{ [edge]: `calc(var(--${name}) - 3px)` }}
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      tabIndex={0}
      onPointerDown={down}
      onKeyDown={key}
    />
  );
}

const ICONS = {
  inbox: <path d="M2 9h3.5l1 2h3l1-2H14M2 9l1.5-6h9L14 9v4H2z" />,
  issues: (
    <>
      <circle cx="8" cy="8" r="6" />
      <circle cx="8" cy="8" r="1.2" fill="currentColor" />
    </>
  ),
  settings: (
    <>
      <path d="M2 4h3m3 0h6M2 8h7m3 0h2M2 12h2m3 0h7" />
      <circle cx="6.5" cy="4" r="1.5" />
      <circle cx="10.5" cy="8" r="1.5" />
      <circle cx="5.5" cy="12" r="1.5" />
    </>
  ),
  gear: (
    <>
      <circle cx="8" cy="8" r="2.1" />
      <path d="M6.3 3.0Q6.3 1.5 7.1 1.4A6.7 6.7 0 0 1 8.9 1.4Q9.7 1.5 9.7 3.0A5.3 5.3 0 0 1 11.5 4.0Q12.7 3.3 13.3 3.9A6.7 6.7 0 0 1 14.2 5.5Q14.5 6.3 13.2 7.0A5.3 5.3 0 0 1 13.2 9.0Q14.5 9.7 14.2 10.5A6.7 6.7 0 0 1 13.3 12.1Q12.7 12.7 11.5 12.0A5.3 5.3 0 0 1 9.7 13.0Q9.7 14.5 8.9 14.6A6.7 6.7 0 0 1 7.1 14.6Q6.3 14.5 6.3 13.0A5.3 5.3 0 0 1 4.5 12.0Q3.3 12.7 2.7 12.1A6.7 6.7 0 0 1 1.8 10.5Q1.5 9.7 2.8 9.0A5.3 5.3 0 0 1 2.8 7.0Q1.5 6.3 1.8 5.5A6.7 6.7 0 0 1 2.7 3.9Q3.3 3.3 4.5 4.0A5.3 5.3 0 0 1 6.3 3.0z" />
    </>
  ),
  help: (
    <>
      <circle cx="8" cy="8" r="6" />
      <path d="M6.3 6.3a1.8 1.8 0 1 1 2.5 1.6c-.5.3-.8.7-.8 1.3M8 11.3v.01" />
    </>
  ),
  diff: <path d="M4.5 2v5M2 4.5h5M9 11.5h5M10 2.5l-4 11" />,
  folder: <path d="M2 4.5h4l1.5 1.5H14v6.5H2z" />,
  plus: <path d="M8 3v10M3 8h10" />,
  check: <path d="M3 8.5l3.2 3.2L13 4.5" />,
  keyboard: <path d="M2 4.5h12v7H2zM4.5 7h.01M7 7h.01M9.5 7h.01M12 7h.01M5 9.5h6" />,
  filter: <path d="M2 3h12L9.5 8.5V13l-3-1.5V8.5z" />,
  refresh: <path d="M13.5 8a5.5 5.5 0 1 1-1.6-3.9M13.5 2.5v3h-3" />,
  pencil: <path d="M10.8 2.7l2.5 2.5L5.5 13H3v-2.5zM9.3 4.2l2.5 2.5" />,
  copy: <path d="M5.5 5.5h7v7h-7zM3.5 10.5v-7h7" />,
  move: <path d="M2.5 8h10M9 4.5L12.5 8 9 11.5" />,
  down: <path d="M4 6l4 4 4-4" />,
  download: <path d="M8 2.5v8M4.5 7.5L8 11l3.5-3.5M2.5 13.5h11" />,
  x: <path d="M4 4l8 8M12 4l-8 8" />,
  lanes: <path d="M2.5 3h3v10h-3zM6.5 3h3v7h-3zM10.5 3h3v4h-3z" />,
  trash: <path d="M2.5 4.5h11M6 4.5V2.5h4v2M4 4.5l.7 9h6.6l.7-9" />,
  terminal: <path d="M2 3h12v10H2zM4.5 6l2 2-2 2M8.5 10h3" />,
  person: (
    <>
      <circle cx="8" cy="5.5" r="2.5" />
      <path d="M3 13.5c.5-3 2.5-4 5-4s4.5 1 5 4" />
    </>
  ),
  alert: <path d="M8 2.5L14.5 13.5H1.5zM8 6.5v3M8 11.5v.01" />,
  // Official logos, paths copied unchanged: Octicons mark-github-16, claude.ai/favicon.svg, stablyai/orca resources/logo.svg.
  github: <path fill="currentColor" stroke="none" d="M6.766 11.328c-2.063-.25-3.516-1.734-3.516-3.656 0-.781.281-1.625.75-2.188-.203-.515-.172-1.609.063-2.062.625-.078 1.468.25 1.968.703.594-.187 1.219-.281 1.985-.281.765 0 1.39.094 1.953.265.484-.437 1.344-.765 1.969-.687.218.422.25 1.515.046 2.047.5.593.766 1.39.766 2.203 0 1.922-1.453 3.375-3.547 3.64.531.344.89 1.094.89 1.954v1.625c0 .468.391.734.86.547C13.781 14.359 16 11.53 16 8.03 16 3.61 12.406 0 7.984 0 3.563 0 0 3.61 0 8.031a7.88 7.88 0 0 0 5.172 7.422c.422.156.828-.125.828-.547v-1.25c-.219.094-.5.156-.75.156-1.031 0-1.64-.562-2.078-1.609-.172-.422-.36-.672-.719-.719-.187-.015-.25-.093-.25-.187 0-.188.313-.328.625-.328.453 0 .844.281 1.25.86.313.452.64.655 1.031.655s.641-.14 1-.5c.266-.265.47-.5.657-.656" />,
  claude: (
    <svg viewBox="0 0 248 248" fill="#D97757" stroke="none">
      <path d="M52.4285 162.873L98.7844 136.879L99.5485 134.602L98.7844 133.334H96.4921L88.7237 132.862L62.2346 132.153L39.3113 131.207L17.0249 130.026L11.4214 128.844L6.2 121.873L6.7094 118.447L11.4214 115.257L18.171 115.847L33.0711 116.911L55.485 118.447L71.6586 119.392L95.728 121.873H99.5485L100.058 120.337L98.7844 119.392L97.7656 118.447L74.5877 102.732L49.4995 86.1905L36.3823 76.62L29.3779 71.7757L25.8121 67.2858L24.2839 57.3608L30.6515 50.2716L39.3113 50.8623L41.4763 51.4531L50.2636 58.1879L68.9842 72.7209L93.4357 90.6804L97.0015 93.6343L98.4374 92.6652L98.6571 91.9801L97.0015 89.2625L83.757 65.2772L69.621 40.8192L63.2534 30.6579L61.5978 24.632C60.9565 22.1032 60.579 20.0111 60.579 17.4246L67.8381 7.49965L71.9133 6.19995L81.7193 7.49965L85.7946 11.0443L91.9074 24.9865L101.714 46.8451L116.996 76.62L121.453 85.4816L123.873 93.6343L124.764 96.1155H126.292V94.6976L127.566 77.9197L129.858 57.3608L132.15 30.8942L132.915 23.4505L136.608 14.4708L143.994 9.62643L149.725 12.344L154.437 19.0788L153.8 23.4505L150.998 41.6463L145.522 70.1215L141.957 89.2625H143.994L146.414 86.7813L156.093 74.0206L172.266 53.698L179.398 45.6635L187.803 36.802L193.152 32.5484H203.34L210.726 43.6549L207.415 55.1159L196.972 68.3492L188.312 79.5739L175.896 96.2095L168.191 109.585L168.882 110.689L170.738 110.53L198.755 104.504L213.91 101.787L231.994 98.7149L240.144 102.496L241.036 106.395L237.852 114.311L218.495 119.037L195.826 123.645L162.07 131.592L161.696 131.893L162.137 132.547L177.36 133.925L183.855 134.279H199.774L229.447 136.524L237.215 141.605L241.8 147.867L241.036 152.711L229.065 158.737L213.019 154.956L175.45 145.977L162.587 142.787H160.805V143.85L171.502 154.366L191.242 172.089L215.82 195.011L217.094 200.682L213.91 205.172L210.599 204.699L188.949 188.394L180.544 181.069L161.696 165.118H160.422V166.772L164.752 173.152L187.803 207.771L188.949 218.405L187.294 221.832L181.308 223.959L174.813 222.777L161.187 203.754L147.305 182.486L136.098 163.345L134.745 164.2L128.075 235.42L125.019 239.082L117.887 241.8L111.902 237.31L108.718 229.984L111.902 215.452L115.722 196.547L118.779 181.541L121.58 162.873L123.291 156.636L123.14 156.219L121.773 156.449L107.699 175.752L86.304 204.699L69.3663 222.777L65.291 224.431L58.2867 220.768L58.9235 214.27L62.8713 208.48L86.304 178.705L100.44 160.155L109.551 149.507L109.462 147.967L108.959 147.924L46.6977 188.512L35.6182 189.93L30.7788 185.44L31.4156 178.115L33.7079 175.752L52.4285 162.873Z" />
    </svg>
  ),
  orca: (
    <svg viewBox="6.667 70.667 318.602 202.667" fill="var(--fg)" stroke="none">
      <path d="m 177.81311,248.33334 c 23.82304,-41.29793 40.54045,-66.84626 49.51207,-75.66667 6.81685,-6.70196 10.07373,-8.7374 20.07265,-12.54475 34.57822,-13.16655 61.04674,-26.78733 72.37222,-37.24295 9.62924,-8.88966 9.34286,-9.01142 -23.43671,-9.964 -35.71756,-1.03796 -43.72989,0.42119 -62.17546,11.323 -16.72118,9.88265 -34.20103,30.11225 -42.74704,49.47157 -2.57353,5.82985 -14.81294,44.3056 -27.96399,87.90747 -2.86036,9.48343 -3.02466,11.71633 -0.86213,11.71633 0.44382,0 7.29659,-11.25 15.22839,-25 z m -65.14644,-8.32267 C 120,239.3326 130.5,237.50979 136,235.95998 c 5.5,-1.5498 12.25,-3.13783 15,-3.52895 2.75,-0.39111 5,-0.95485 5,-1.25275 0,-0.29789 2.15135,-7.58487 4.78078,-16.19328 8.49209,-27.80201 12.21334,-40.41629 21.13747,-71.65166 4.81891,-16.86667 11.23502,-39.185 14.25802,-49.596301 5.12803,-17.66103 5.74763,-23.07037 2.64253,-23.07037 -1.84887,0 -4.07048,6.908293 -16.72243,52.000001 -21.78975,77.65896 -20.80806,74.74393 -26.84794,79.72251 -7.5925,6.25838 -25.03916,14.82524 -36.10856,17.73044 -17.0947,4.48656 -33.410599,3.86724 -53.116765,-2.01622 -18.569242,-5.54403 -23.142662,-5.80284 -33.639754,-1.9037 -5.875424,2.18242 -9.864152,5.04363 -16.716684,11.99127 -4.95,5.0187 -9.0000001,10.02884 -9.0000001,11.13364 0,1.75174 5.9276921,2.00299 46.3333351,1.96383 25.483334,-0.0247 52.333338,-0.59969 59.666668,-1.27777 z M 252.69513,104.63708 c 12.18267,-3.48651 15.77304,-7.895503 9.63821,-11.835773 -10.19296,-6.546726 -36.19849,-1.77301 -41.19436,7.561863 -1.2556,2.3461 -0.98698,3.2037 1.68353,5.375 2.69471,2.19098 4.59991,2.47691 12.53928,1.88189 5.14899,-0.3859 12.94899,-1.72824 17.33334,-2.98298 z" />
    </svg>
  ),
};
type IconName = keyof typeof ICONS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg
      className="icon-svg"
      viewBox="0 0 16 16"
      width="16"
      height="16"
      aria-hidden="true"
      focusable="false"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {ICONS[name]}
    </svg>
  );
}

/** `hotkey`: `?` toggles the list too, for pages that already had that key. */
/** The large drawing in src-tauri/icons/icon.svg, without its tile. */
export function Logo() {
  return (
    <svg className="logo" viewBox="63 147 386 218" width="35" height="20" aria-hidden="true" focusable="false">
      <path
        d="M182 166L82 256L182 346M330 166L430 256L330 346"
        fill="none"
        stroke="currentColor"
        strokeWidth="38"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        className="logo-pupil"
        fillRule="evenodd"
        d="M256 198A58 58 0 0 1 256 314H208Q198 314 198 304V256A58 58 0 0 1 256 198ZM233 256a23 23 0 1 0 46 0a23 23 0 1 0 -46 0Z"
      />
    </svg>
  );
}

export function KeysHelp({ keys, hotkey }: { keys: [string, string][]; hotkey?: boolean }) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if ((e.target as HTMLElement).closest?.("input, textarea, select, [contenteditable]")) return;
      if (hotkey && e.key === "?") setOpen((o) => !o);
      else if (e.key === "Escape" && open) setOpen(false);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [hotkey, open]);
  useCommands(() => [{ group: "Go to", label: "Keyboard shortcuts", keys: hotkey ? "?" : undefined, run: () => setOpen(true) }]);
  return (
    <>
      <button
        className="icon-btn"
        title="Keyboard shortcuts"
        aria-label="Keyboard shortcuts"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        <Icon name="keyboard" />
      </button>
      {open && (
        <div className="palette-bg" onClick={() => setOpen(false)}>
          <div className="palette help" role="dialog" aria-label="Keyboard shortcuts" onClick={(e) => e.stopPropagation()}>
            <h3>Keyboard</h3>
            <dl>
              {keys.map(([k, what]) => (
                <div key={k}>
                  <dt>
                    {k.split("  ").map((x) => (
                      <kbd key={x}>{x}</kbd>
                    ))}
                  </dt>
                  <dd>{what}</dd>
                </div>
              ))}
            </dl>
          </div>
        </div>
      )}
    </>
  );
}
