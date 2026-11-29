// The appearance chosen in Settings (theme, density), kept in this browser's storage: applied
// here, before the page draws, so it never shows the other theme first. A plain script, not
// a module, so it runs at once. See settings.js.
(function () {
  try {
    const theme = localStorage.getItem("umm.theme");
    if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
    if (localStorage.getItem("umm.density") === "compact") document.documentElement.dataset.density = "compact";
  } catch {
    // No storage (a private window): the system's theme, and the usual density.
  }
})();
