// The first page: it only shows that the page can ask the app things and that the
// picture behind it is being drawn. The real interface replaces it.
const { invoke } = window.__TAURI__.core;

async function refresh() {
  const about = await invoke("about");
  document.getElementById("adapter").textContent = `${about.adapter} · ${about.backend}`;
  document.getElementById("frames").textContent = `${about.frames} frames drawn`;
}

invoke("page_ready");
refresh();
setInterval(refresh, 500);
