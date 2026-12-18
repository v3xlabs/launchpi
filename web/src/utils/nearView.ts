import { onCleanup } from "solid-js";

export type WatchNear = (element: Element, onChange: (isNear: boolean) => void) => void;

export const createNearView = (rootMargin: string): WatchNear => {
  const callbacks = new Map<Element, (isNear: boolean) => void>();
  const observer = new IntersectionObserver(
    (records) => {
      for (const record of records) callbacks.get(record.target)?.(record.isIntersecting);
    },
    { rootMargin },
  );

  onCleanup(() => observer.disconnect());

  return (element, onChange) => {
    callbacks.set(element, onChange);
    observer.observe(element);
    onCleanup(() => {
      observer.unobserve(element);
      callbacks.delete(element);
    });
  };
};
