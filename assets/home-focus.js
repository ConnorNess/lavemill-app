(() => {
    const active = new WeakMap();
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    let pendingMode;

    function animateFocus(overview) {
        // Measure the visible positions before the layout changes, including any interrupted motion.
        const parts = overview.querySelectorAll(".home-overview-activity, .host-stats-panel");
        const previous = Array.from(parts, part => [part, part.getBoundingClientRect()]);
        active.get(overview)?.();

        const animations = [];
        const controller = new AbortController();
        const { signal } = controller;

        function finish() {
            observer.disconnect();
            clearTimeout(timeout);
            controller.abort();
            for (const animation of animations) animation.cancel();
            if (active.get(overview) === finish) {
                active.delete(overview);
                delete overview.dataset.focusAnimating;
            }
        }

        const observer = new MutationObserver(() => {
            observer.disconnect();
            clearTimeout(timeout);
            for (const [part, from] of previous) {
                if (!overview.contains(part) || !from.width || !from.height) continue;
                const to = part.getBoundingClientRect();
                if (!to.width || !to.height) continue;
                const x = from.left - to.left;
                const y = from.top - to.top;
                if ([x, y, from.width - to.width, from.height - to.height].every(delta => Math.abs(delta) < 0.5)) continue;
                const animation = part.animate([
                    { transformOrigin: "0 0", transform: `translate(${x}px, ${y}px) scale(${from.width / to.width}, ${from.height / to.height})`, opacity: 0.9 },
                    { transformOrigin: "0 0", transform: "none", opacity: 1 },
                ], { duration: 280, easing: "cubic-bezier(0.25, 0.68, 0.3, 1)", fill: "both" });
                animations.push(animation);
            }
            if (animations.length) overview.dataset.focusAnimating = "";
            Promise.allSettled(animations.map(animation => animation.finished)).then(finish);
        });
        const timeout = setTimeout(finish, 1000);
        active.set(overview, finish);
        observer.observe(overview, { attributes: true, attributeFilter: ["data-focus"] });
        window.addEventListener("resize", finish, { signal });
        motion.addEventListener("change", finish, { signal });
    }

    window.lavemillApplyPendingHomeFocus = () => {
        const mode = pendingMode;
        pendingMode = undefined;
        if (mode) document.querySelector(`.home-overview .home-focus-button[value="${mode}"]`)?.click();
    };

    document.addEventListener("click", event => {
        const button = event.target?.closest?.(".home-focus-button");
        const overview = button?.closest(".home-overview");
        if (!overview || !button.value) return;

        if (overview.dataset.focus !== button.value && !motion.matches && overview.animate) {
            animateFocus(overview);
        }

        if (document.documentElement.hasAttribute("data-home-focus-ready")) return;

        // The server-rendered controls can be used while the app starts.
        pendingMode = button.value;
        overview.dataset.focus = button.value;
        for (const control of overview.querySelectorAll(".home-focus-button")) {
            control.setAttribute("aria-pressed", control === button);
        }
    }, { capture: true });
})();
