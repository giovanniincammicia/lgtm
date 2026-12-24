import { Toast } from "@base-ui/react/toast";
import { Icon } from "./ui";

const manager = Toast.createToastManager();

type Options = { detail?: string; action?: { label: string; run: () => void }; error?: boolean };

const reading = (text: string) => Math.max(12000, text.length * 80);

function content(title: string, { detail, action, error }: Options = {}) {
  return {
    title,
    description: detail,
    type: error ? "error" : "done",
    priority: error ? ("high" as const) : ("low" as const),
    timeout: error ? reading(title + (detail ?? "")) : 5000,
    actionProps: action && { children: action.label, onClick: action.run },
  };
}

/** The same message again replaces the one on screen. */
export const toast = (title: string, options?: Options) => void manager.add({ id: `${title}\n${options?.detail ?? ""}`, ...content(title, options) });

export const toastError = (e: unknown) => toast(e instanceof Error ? e.message : String(e), { error: true });

/** Stays while `work` runs, then says what it resolved to, or its error. */
export const toastWhile = (busy: string, work: Promise<string>) =>
  void manager.promise(work, { loading: { title: busy }, success: (s) => content(s), error: (e) => content(String(e), { error: true }) }).catch(() => {});

export function Toaster() {
  return (
    <Toast.Provider toastManager={manager}>
      <Toast.Portal>
        <Toast.Viewport className="toasts">
          <Toasts />
        </Toast.Viewport>
      </Toast.Portal>
    </Toast.Provider>
  );
}

function Toasts() {
  const { toasts, close } = Toast.useToastManager();
  return toasts.map((t) => (
    <Toast.Root key={t.id} toast={t} className="toast" swipeDirection={[]}>
      <Toast.Content className="toast-body">
        <Toast.Title render={<p />} />
        <Toast.Description className="muted" />
      </Toast.Content>
      <Toast.Action onClick={() => close(t.id)} />
      <Toast.Close className="icon-btn" aria-label="Close">
        <Icon name="x" />
      </Toast.Close>
    </Toast.Root>
  ));
}
