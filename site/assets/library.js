// The search box above the list of apps. Without scripts the whole list stays visible.
(() => {
  "use strict";
  const label = document.querySelector(".library-search");
  const box = label?.querySelector("input");
  const rows = [...document.querySelectorAll(".library > li")];
  const resources = document.querySelector(".library-resources");
  const none = document.querySelector(".library-none");
  if (!box || !none || !rows.length) return;
  label.hidden = false;
  box.addEventListener("input", () => {
    const words = box.value.toLowerCase().split(/\s+/);
    for (const row of rows) {
      row.hidden = !words.every(word => row.textContent.toLowerCase().includes(word));
    }
    if (resources) resources.hidden = !resources.querySelector("li:not([hidden])");
    none.hidden = rows.some(row => !row.hidden);
  });
})();
