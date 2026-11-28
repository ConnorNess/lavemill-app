const storageKey = "lavemill-history-generation";
const activeKey = "lavemill-current-view";
const oauthKey = "lavemill-calendar-return";
const newGeneration = () => crypto.randomUUID?.() ?? String(Math.random());
const storage = (operation) => {
    try { return operation(sessionStorage); }
    catch { return null; }
};
let generation = storage((tab) => tab.getItem(storageKey)) ?? newGeneration();
storage((tab) => tab.setItem(storageKey, generation));
let active = history.state?.lavemill;
// Dioxus initializes its own scroll state before this script runs after a reload.
if (!active && performance.getEntriesByType("navigation")[0]?.type === "reload") {
    active = storage((tab) => JSON.parse(tab.getItem(activeKey)));
}
history.scrollRestoration = "manual";

const remember = () => storage((tab) => {
    if (active?.generation === generation) tab.setItem(activeKey, JSON.stringify(active));
    else tab.removeItem(activeKey);
});

const saveScroll = () => {
    if (!active || history.state?.lavemill?.id !== active.id) return;
    const scroll = [window.scrollX, window.scrollY];
    if (active.scroll?.every((value, index) => value === scroll[index])) return;
    active = { ...active, scroll };
    history.replaceState({ lavemill: active }, "", "/");
    remember();
};

window.lavemillHistory = {
    write(entry, mode) {
        if (mode === "reset") {
            generation = newGeneration();
            storage((tab) => tab.setItem(storageKey, generation));
        }
        if (mode === "push") saveScroll();
        active = {
            entry,
            generation,
            id: newGeneration(),
            scroll: mode === "restore" && active?.generation === generation
                ? active.scroll
                : [0, 0],
        };
        if (mode === "push") history.pushState({ lavemill: active }, "", "/");
        else history.replaceState({ lavemill: active }, "", "/");
        remember();
    },
};

const current = () => active?.generation === generation ? active : null;
let scrollTimer;
window.addEventListener("scroll", () => {
    clearTimeout(scrollTimer);
    scrollTimer = setTimeout(saveScroll, 200);
}, { passive: true });
window.addEventListener("pagehide", saveScroll);
window.addEventListener("popstate", (event) => {
    clearTimeout(scrollTimer);
    window.lavemillStopTransition?.();
    active = event.state?.lavemill;
    remember();
    dioxus.send(["traverse", current()?.entry ?? null, current()?.scroll ?? null, null, !!event.hasUAVisualTransition]);
});

let notice = null;
try {
    const returned = JSON.parse(storage((tab) => tab.getItem(oauthKey)));
    if (returned && Date.now() - returned.time < 300000) notice = returned.notice;
} catch {
    // A malformed handoff is treated as a normal visit.
}
storage((tab) => tab.removeItem(oauthKey));
dioxus.send(["start", current()?.entry ?? null, current()?.scroll ?? null, notice, true]);
