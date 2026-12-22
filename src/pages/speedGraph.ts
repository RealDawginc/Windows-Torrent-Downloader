import { formatSpeed } from "../format";
import { linePath, MOST, speedsOf } from "../speeds";
import { h } from "./page";

const HEIGHT = 40;

function draw(kind: string): SVGPathElement {
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("class", kind);
  return p;
}

/** A torrent's speed over the last two minutes. The small one, for lists, shows only the download. */
export function speedGraph(id: string, small: boolean): { el: HTMLElement; update: () => void } {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", `0 0 ${MOST - 1} ${HEIGHT}`);
  svg.setAttribute("preserveAspectRatio", "none");
  svg.setAttribute("role", "img");
  const area = draw("area");
  const down = draw("down");
  const up = draw("up");
  svg.append(area, down, ...(small ? [] : [up]));
  const plot = h("div", { class: "plot" }, svg);

  const peakText = h("span");
  const note = h("span", {}, "Last 2 minutes");
  const key = (cls: string, name: string) => h("span", { class: `key ${cls}` }, name);
  const mark = h("div", { class: "mark" });
  mark.hidden = true;
  let at: number | null = null; // seconds ago the pointer is on

  function tell(): void {
    const s = speedsOf(id);
    const i = at === null ? -1 : s.down.length - 1 - at;
    mark.hidden = i < 0;
    note.textContent = i < 0 ? "Last 2 minutes" : `${at === 0 ? "Now" : `${at} s ago`} · Down ${formatSpeed(s.down[i])} · Up ${formatSpeed(s.up[i])}`;
    if (at !== null) mark.style.left = `${(1 - at / (MOST - 1)) * 100}%`;
  }
  if (!small) {
    plot.append(mark);
    plot.addEventListener("pointermove", (e) => {
      const r = plot.getBoundingClientRect();
      at = Math.round((1 - Math.min(1, Math.max(0, (e.clientX - r.left) / r.width))) * (MOST - 1));
      tell();
    });
    plot.addEventListener("pointerleave", () => ((at = null), tell()));
  }

  const el = small
    ? h("div", { class: "speed-graph small" }, plot)
    : h("div", { class: "speed-graph" }, h("div", { class: "graph-row" }, key("down", "Download"), key("up", "Upload"), h("span", { class: "spacer" }), peakText), plot, h("div", { class: "graph-row" }, note));
  return {
    el,
    update() {
      const s = speedsOf(id);
      const peak = Math.max(0, ...s.down, ...(small ? [] : s.up));
      const max = peak * 1.1 || 1;
      const line = linePath(s.down, max, HEIGHT);
      down.setAttribute("d", line);
      area.setAttribute("d", line && `${line}V${HEIGHT}H${MOST - s.down.length}Z`);
      up.setAttribute("d", linePath(s.up, max, HEIGHT));
      peakText.textContent = `Highest ${formatSpeed(peak)}`;
      svg.setAttribute("aria-label", `Speed over the last 2 minutes, highest ${formatSpeed(peak)}`);
      tell();
    },
  };
}
