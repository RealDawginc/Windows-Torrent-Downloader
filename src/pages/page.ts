import type { Route } from "../router";
import { changeSettings, type Settings } from "../api";

/** A page renders into `el`. It may return a cleanup function, called on navigation away. */
export type PageRender = (el: HTMLElement, route: Route) => void | (() => void);

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> = {},
  ...children: (Node | string | null | undefined | false)[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "class") el.className = v;
    else el.setAttribute(k, v);
  }
  for (const c of children) {
    if (c === null || c === undefined || c === false) continue;
    el.append(typeof c === "string" ? document.createTextNode(c) : c);
  }
  return el;
}

/** Animates `el` once, unless animations are off. The page refreshes itself often; unlike a CSS animation this never plays again by itself. */
export function animate(el: HTMLElement, frames: Keyframe[], ms = 250, delay = 0): Promise<unknown> {
  if (document.documentElement.classList.contains("still")) return Promise.resolve();
  return el.animate(frames, { duration: ms, delay, easing: "cubic-bezier(0.1, 0.9, 0.2, 1)", fill: "both" }).finished.then((a) => a.cancel(), () => {});
}

export const RISE: Keyframe[] = [{ opacity: 0, translate: "0 16px" }, { opacity: 1, translate: "0" }];
export const POP: Keyframe[] = [{ opacity: 0, scale: 0.6 }, { opacity: 1, scale: 1 }];

/** Fades something out, then removes it. Clicks and keys pass it by meanwhile. */
export function leave(el: HTMLElement, frames: Keyframe[] = [{}, { opacity: 0 }]): void {
  el.inert = true;
  if (document.documentElement.classList.contains("still")) return el.remove();
  el.animate(frames, { duration: 130, easing: "ease-in", fill: "forwards" }).finished.finally(() => el.remove());
}

export function icon(codepoint: string, cls = "icon"): HTMLElement {
  const i = h("i", { class: cls });
  i.textContent = codepoint;
  return i;
}

export const ICONS = {
  chevron: "\uE76C",
  download: "\uE896",
  pause: "\uE769",
  play: "\uE768",
  cancel: "\uE711",
  folder: "\uE8B7",
  error: "\uE783",
  info: "\uE946",
  delete: "\uE74D",
  sync: "\uE895",
  list: "\uE8FD",
  speed: "\uEC4A",
  theme: "\uE790",
  upload: "\uE898",
  add: "\uE710",
  people: "\uE716",
  file: "\uE8A5",
  unpack: "\uE7B8",
  check: "\uE73E",
  bell: "\uEA8F",
};

/** A card row like the ones in Windows Settings. */
export function card(opts: {
  icon?: HTMLElement;
  primary: string | Node;
  secondary?: string | Node | null;
  right?: (Node | null | false)[];
  onClick?: () => void;
  extraClass?: string;
}): HTMLElement {
  const c = h(
    "div",
    { class: `card${opts.onClick ? " clickable" : ""}${opts.extraClass ? " " + opts.extraClass : ""}` },
    opts.icon ?? null,
    h("div", { class: "text" }, h("div", { class: "primary" }, opts.primary), opts.secondary ? h("div", { class: "secondary" }, opts.secondary) : null),
    ...(opts.right ?? []),
  );
  if (opts.onClick) {
    c.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).closest("button, select, input")) return;
      opts.onClick!();
    });
  }
  return c;
}

export function button(label: string | Node, onClick: () => void, cls = "btn"): HTMLButtonElement {
  const b = h("button", { class: cls }, label);
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    onClick();
  });
  return b;
}

/** Windows 11 toggle switch with "On"/"Off" beside it. */
export function toggleSwitch(on: boolean, onChange: (on: boolean) => void, label: string): HTMLElement {
  const sw = h("button", { class: "toggle", role: "switch", "aria-label": label }, h("span", { class: "knob" }));
  const el = h("span", { class: "toggle-wrap" }, h("span", { class: "toggle-state" }), sw);
  setToggle(el, on);
  sw.addEventListener("click", (e) => {
    e.stopPropagation();
    const next = !sw.classList.contains("on");
    setToggle(el, next);
    onChange(next);
  });
  return el;
}

/** Moves a `toggleSwitch` without telling anyone. */
export function setToggle(el: HTMLElement, on: boolean): void {
  const sw = el.querySelector(".toggle")!;
  sw.classList.toggle("on", on);
  sw.setAttribute("aria-checked", String(on));
  el.querySelector(".toggle-state")!.textContent = on ? "On" : "Off";
}

export function iconButton(glyph: string, title: string, onClick: () => void): HTMLButtonElement {
  const b = button(icon(glyph), onClick, "btn icon-btn");
  b.title = title;
  b.setAttribute("aria-label", title);
  return b;
}

/** Windows 11 style content dialog. Resolves true for the primary button, and closes with false when
 * `done` fires. `secondary: null` leaves only the primary button. */
export function dialog(opts: { title: string; body: Node | string; primary: string; secondary?: string | null; danger?: boolean; done?: AbortSignal }): Promise<boolean> {
  return new Promise((resolve) => {
    const close = (v: boolean) => {
      leave(backdrop);
      void animate(box, [{}, { scale: 0.96 }], 130);
      document.removeEventListener("keydown", onKey);
      resolve(v);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close(false);
    };
    const primary = button(opts.primary, () => close(true), "btn accent");
    const box = h(
      "div",
      { class: "dialog", role: "dialog", "aria-modal": "true" },
      h("div", { class: "body" }, h("h2", {}, opts.title), typeof opts.body === "string" ? h("p", {}, opts.body) : opts.body),
      h("div", { class: "footer" }, primary, opts.secondary === null ? null : button(opts.secondary ?? "Cancel", () => close(false))),
    );
    const backdrop = h("div", { class: "dialog-backdrop" }, box);
    document.addEventListener("keydown", onKey);
    opts.done?.addEventListener("abort", () => close(false), { once: true });
    document.body.append(backdrop);
    void animate(backdrop, [{ opacity: 0 }, { opacity: 1 }], 150);
    void animate(box, [{ scale: 1.06 }, { scale: 1 }]);
    primary.focus();
  });
}

/** Short message at the bottom of the window. */
export function toast(message: string, isError = false): void {
  const t = h("div", { class: `toast${isError ? " error" : ""}`, role: "status" }, message);
  document.body.append(t);
  void animate(t, [{ opacity: 0, translate: "0 24px" }, { opacity: 1, translate: "0" }]);
  setTimeout(() => leave(t, [{}, { opacity: 0, translate: "0 24px" }]), 5000);
}

/** Saves a change to the settings; a failure shows as a toast. */
export function saveSettings(edit: (s: Settings) => void): Promise<void> {
  return changeSettings(edit).catch((e) => toast(errText(e), true));
}

export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
