// Formatted text from elsewhere: BBCode (Nexus Mods and Steam Workshop descriptions), turned
// into elements. Nothing in the text is ever HTML to the
// page: each piece becomes an element or a text node, so a tag in it shows as the text it is.
// Links open in the browser (web addresses only); pictures show as their description.

import { api } from "./api.js";
import { h } from "./dom.js";
import { attempt } from "./state.js";

/// A link's words, opening `url` in the browser; just the words for anything but a web address.
function link(words, url) {
  if (!/^https?:\/\/[^\s]+$/i.test(url || "")) return words;
  return h(
    "a",
    {
      href: "#",
      class: "rt-link",
      title: url,
      onclick: (e) => {
        e.preventDefault();
        attempt(() => api.openLink(url));
      },
    },
    words,
  );
}

// ----- BBCode -----

// The tags BBCode text uses on Nexus Mods and the Steam Workshop; any other bracketed word
// ("[WIP]") is text.
const TAGS = new Set(["b", "i", "u", "s", "strike", "url", "email", "color", "size", "font", "center", "left", "right", "quote", "code", "spoiler", "img", "list", "olist", "*", "h1", "h2", "h3", "heading", "line", "hr", "youtube", "sup", "sub", "noparse", "table", "tr", "td", "th"]);
const BLOCK = new Set(["center", "left", "right", "quote", "code", "spoiler", "list", "olist", "h1", "h2", "h3", "heading", "table", "tr"]);
const TOKEN = /\[(\/?)([a-z0-9*]+)(?:=([^\]]*))?\]|<br\s*\/?>|<\/?[a-z][^>]*>|&(amp|lt|gt|quot|#39|#x27|nbsp);/gi;
const ENTITY = { amp: "&", lt: "<", gt: ">", quot: '"', "#39": "'", "#x27": "'", nbsp: " " };

/// BBCode as a tree: `{ tag, arg, kids }` nodes and strings, with HTML line breaks as
/// newlines, other HTML tags dropped and entities decoded.
function bbTree(text) {
  const root = { tag: "", kids: [] };
  const stack = [root];
  const top = () => stack[stack.length - 1];
  const add = (x) => {
    const kids = top().kids;
    if (typeof x === "string" && typeof kids[kids.length - 1] === "string") kids[kids.length - 1] += x;
    else kids.push(x);
  };
  let at = 0;
  for (const m of String(text || "").matchAll(TOKEN)) {
    if (m.index > at) add(text.slice(at, m.index));
    at = m.index + m[0].length;
    const raw = m[0];
    if (m[4]) add(ENTITY[m[4].toLowerCase()]);
    else if (/^<br/i.test(raw)) add("\n");
    else if (raw.startsWith("<")) continue;
    else {
      const tag = m[2].toLowerCase();
      if (!TAGS.has(tag)) {
        add(raw);
        continue;
      }
      if (m[1]) {
        // A closing tag: back out to its opening one, if open.
        const k = stack.map((n) => n.tag).lastIndexOf(tag);
        if (k > 0) stack.length = k;
        else if (tag === "list" || tag === "olist") {
          const kl = stack.map((n) => n.tag).lastIndexOf("*");
          if (kl > 0) stack.length = kl;
        }
      } else if (tag === "*") {
        // A list item runs to the next one, or the list's end.
        if (top().tag === "*") stack.pop();
        const node = { tag, arg: "", kids: [] };
        add(node);
        stack.push(node);
      } else if (tag === "line" || tag === "hr") {
        add({ tag, kids: [] });
      } else {
        const node = { tag, arg: m[3] ?? "", kids: [] };
        add(node);
        stack.push(node);
      }
    }
  }
  if (at < String(text || "").length) add(text.slice(at));
  return root;
}

/// BBCode as elements. `inline`: for a line in a list (its blocks run on, newlines are spaces,
/// lists and quotes flattened). `max`: at most this many characters of its text, then "…".
export function bbcode(text, { inline: flat = false, max = Infinity } = {}) {
  let left = max;
  const cut = (s) => {
    if (left <= 0) return "";
    const t = flat ? s.replace(/\s*\n\s*/g, " ") : s;
    if (t.length <= left) {
      left -= t.length;
      return t;
    }
    const part = t.slice(0, left).trimEnd() + "…";
    left = 0;
    return part;
  };
  // Newlines as line breaks.
  const text_ = (s) => {
    const t = cut(s);
    if (flat || !t.includes("\n")) return t;
    return t.split("\n").flatMap((p, i) => (i ? [h("br"), p] : [p]));
  };
  const kidsOf = (n) => n.kids.map(render).flat();
  function render(n) {
    if (typeof n === "string") return text_(n);
    if (left <= 0) return [];
    const kids = () => kidsOf(n);
    switch (n.tag) {
      case "b":
        return h("strong", {}, kids());
      case "i":
        return h("em", {}, kids());
      case "u":
        return h("u", {}, kids());
      case "s":
      case "strike":
        return h("s", {}, kids());
      case "sup":
        return h("sup", {}, kids());
      case "sub":
        return h("sub", {}, kids());
      case "code":
        return flat ? h("code", {}, kids()) : h("pre", { class: "rt-code" }, h("code", {}, kids()));
      case "url":
      case "email": {
        const inner = kids();
        const url = n.arg || n.kids.filter((k) => typeof k === "string").join("");
        return n.tag === "url" ? link(inner, url.trim()) : inner;
      }
      // Pictures and videos: nothing to show here.
      case "img":
      case "youtube":
        return [];
      case "line":
      case "hr":
        return flat ? " " : h("hr", { class: "rt-rule" });
      case "*":
        return flat ? [" · ", ...kids()] : h("li", {}, kids());
      case "list":
      case "olist":
        return flat ? kids() : h(n.tag === "olist" || n.arg === "1" ? "ol" : "ul", { class: "rt-list" }, kids().filter((k) => !(typeof k === "string" && !k.trim())));
      case "h1":
      case "h2":
      case "h3":
      case "heading":
        return flat ? h("strong", {}, kids()) : h("h5", { class: "rt-h" }, kids());
      case "quote":
        return flat ? kids() : h("blockquote", { class: "rt-quote" }, kids());
      case "spoiler":
        return flat ? [] : h("details", { class: "rt-spoiler" }, h("summary", {}, "Spoiler"), kids());
      case "center":
        return flat ? kids() : h("div", { class: "rt-center" }, kids());
      case "td":
      case "th":
        return [...kids(), " "];
      // Colours, sizes and fonts are the site's styling, not UMM's: their text as it is.
      default:
        return BLOCK.has(n.tag) && !flat ? h("div", {}, kids()) : kids();
    }
  }
  const out = kidsOf(bbTree(text));
  // Leading and trailing breaks left by the tags around the text.
  while (out.length && (out[0]?.tagName === "BR" || (typeof out[0] === "string" && !out[0].trim()))) out.shift();
  while (out.length && (out[out.length - 1]?.tagName === "BR" || (typeof out[out.length - 1] === "string" && !out[out.length - 1].trim()))) out.pop();
  return out;
}
