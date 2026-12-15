import { useEffect, type RefObject } from "react";

import { useUIStore } from "../state/ui";

/**
 * Keep the keyboard on `ref` while `wants` holds: when it starts to, when focus is asked
 * back (`requestFocus`), and when the last minibuffer or picker closes. Closing one
 * removes the element that had the keyboard, so whatever holds it takes it back then,
 * whether or not the command that closed it asked: an `M-x` command with nothing to do
 * must not leave the keys on `<body>`. While one is open it keeps the keyboard.
 */
export function useKeyboardFocus(ref: RefObject<HTMLElement | null>, wants: boolean): void {
  const modalOpen = useUIStore((s) => s.modalDepth > 0);
  const focusRequest = useUIStore((s) => s.focusRequest);
  useEffect(() => {
    if (wants && !modalOpen) ref.current?.focus({ preventScroll: true });
  }, [wants, modalOpen, focusRequest, ref]);
}
