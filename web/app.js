const DEMO_ITEMS = [
  { id: 1, tab: "history", pinned: true, badge: "</>", title: "pub fn search(query: &str) -> Vec<SearchHit>", meta: "VS Code · Just now" },
  { id: 2, tab: "history", pinned: true, badge: "URL", title: "https://github.com/KanzuXHorizon/glyph-clipboard", meta: "Microsoft Edge · 2m ago" },
  { id: 3, tab: "history", pinned: true, badge: "TXT", title: "Hoàn thiện giao diện Fluent 2 và kiểm tra tiếng Việt.", meta: "Notepad · 5m ago" },
  { id: 4, tab: "history", pinned: true, badge: "", isColor: true, title: "#91AFFF", meta: "RGB(145, 175, 255) · Figma" },
  { id: 5, tab: "history", pinned: false, badge: "{}", title: "{\"status\":\"ok\",\"renderer\":\"tiny-skia\"}", meta: "Windows Terminal · 18m ago" },
  { id: 6, tab: "history", pinned: false, badge: "IMG", title: "Screenshot · 960 × 540", meta: "Snipping Tool · 24m ago" },
  { id: 101, tab: "snippets", pinned: false, badge: ";now", title: "Today's date & time", meta: "Dynamic snippet" },
  { id: 102, tab: "snippets", pinned: false, badge: ";sig", title: "Email signature", meta: "Dynamic snippet" }
];

let currentTab = "history";
let selectedId = 1;

const listEl = document.getElementById("simList");
const searchEl = document.getElementById("simSearch");
const statusEl = document.getElementById("simStatus");
const copyBtn = document.getElementById("copyBtn");
const installCmd = document.getElementById("installCmd");

function renderSim() {
  const q = (searchEl.value || "").trim().toLowerCase();
  const rows = DEMO_ITEMS.filter((it) => {
    if (currentTab === "snippets") return it.tab === "snippets";
    if (currentTab === "pinned") return it.tab === "history" && it.pinned;
    return it.tab === "history";
  }).filter((it) => {
    if (!q) return true;
    return it.title.toLowerCase().includes(q) || it.meta.toLowerCase().includes(q) || it.badge.toLowerCase().includes(q);
  });

  if (!rows.length) {
    listEl.innerHTML = `<div style="padding:28px;text-align:center;color:#7c8394;font-size:13px;">No matching items</div>`;
    return;
  }

  listEl.innerHTML = rows.map((it) => `
    <div class="sim-row ${it.id === selectedId ? "selected" : ""}" data-id="${it.id}">
      <div class="sim-ico ${it.isColor ? "color" : ""}">${it.isColor ? "" : it.badge}</div>
      <div class="sim-text">
        <div class="sim-title">${escapeHtml(it.title)}</div>
        <div class="sim-meta">${escapeHtml(it.meta)}</div>
      </div>
    </div>
  `).join("");

  listEl.querySelectorAll(".sim-row").forEach((el) => {
    el.addEventListener("click", () => {
      const id = Number(el.dataset.id);
      selectedId = id;
      const item = DEMO_ITEMS.find((x) => x.id === id);
      if (item) {
        statusEl.textContent = `Copied: ${item.title.slice(0, 28)}${item.title.length > 28 ? "…" : ""}`;
      }
      renderSim();
    });
  });
}

function escapeHtml(s) {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

document.querySelectorAll(".sim-tab").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".sim-tab").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    currentTab = btn.dataset.tab;
    renderSim();
  });
});

searchEl.addEventListener("input", renderSim);

copyBtn.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(installCmd.textContent.trim());
    copyBtn.textContent = "Copied!";
    setTimeout(() => (copyBtn.textContent = "Copy"), 1600);
  } catch {
    copyBtn.textContent = "Select & Copy";
  }
});

renderSim();
