window.lavemillIntroduceHostStats = async (headingId) => {
    const panel = document.getElementById(headingId)?.closest(".host-stats-panel");
    const overview = panel?.closest(".home-overview");
    const loader = panel?.querySelector(".host-loader");
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    if (!loader?.animate || !overview || motion.matches || overview.dataset.focus === "activity") return;

    const gauges = [...panel.querySelectorAll("button.host-capacity-ring")];
    const size = loader.offsetWidth;
    if (!gauges.length || !size) return;

    const bounds = panel.getBoundingClientRect();
    const start = loader.parentElement.getBoundingClientRect();
    const rotation = getComputedStyle(loader).transform;
    const matrix = rotation === "none" ? new DOMMatrix() : new DOMMatrix(rotation);
    let angle = (Math.atan2(matrix.b, matrix.a) * 180 / Math.PI + 360) % 360;
    let from = { x: start.left + start.width / 2, y: start.top + start.height / 2, size };

    const copy = document.createElement("span");
    copy.className = "host-loader host-intro-flight";
    copy.setAttribute("aria-hidden", "true");
    copy.style.inlineSize = size + "px";
    panel.append(copy);
    panel.dataset.hostIntroPlaying = "";

    const controller = new AbortController();
    const { signal } = controller;
    let animation;
    const stop = () => controller.abort();
    signal.addEventListener("abort", () => animation?.cancel(), { once: true });
    window.addEventListener("resize", stop, { signal });
    motion.addEventListener("change", stop, { signal });
    panel.addEventListener("focusin", stop, { signal });
    const resize = new ResizeObserver(() => {
        const current = panel.getBoundingClientRect();
        if (current.width !== bounds.width || current.height !== bounds.height) stop();
    });
    resize.observe(panel);
    const mode = new MutationObserver(stop);
    mode.observe(overview, { attributes: true, attributeFilter: ["data-focus"] });

    function transform(point, rotation) {
        const x = point.x - bounds.left - size / 2;
        const y = point.y - bounds.top - size / 2;
        return `translate(${x}px, ${y}px) rotate(${rotation}deg) scale(${point.size / size})`;
    }

    async function animate(element, frames, options) {
        animation = element.animate(frames, options);
        await animation.finished;
        animation.cancel();
    }

    try {
        for (const gauge of gauges) {
            if (signal.aborted || !panel.isConnected) break;
            const target = gauge.getBoundingClientRect();
            const to = { x: target.left + target.width / 2, y: target.top + target.height / 2, size: target.width };
            const lastTurn = angle > 0.1 && angle < 359.9 ? 360 : angle;
            copy.hidden = false;
            await animate(copy, [
                { transform: transform(from, angle) },
                { transform: transform(to, lastTurn) },
            ], { duration: 230, easing: "cubic-bezier(0.35, 0, 0.22, 1)", fill: "both" });

            copy.hidden = true;
            gauge.dataset.hostIntroArrived = "";
            await animate(gauge, [
                { "--host-gauge-fill": "0" },
                { "--host-gauge-fill": "1" },
            ], { duration: 275, easing: "ease-out", fill: "both" });
            from = to;
            angle = 0;
        }
    } catch (error) {
        if (error.name !== "AbortError") throw error;
    } finally {
        stop();
        resize.disconnect();
        mode.disconnect();
        copy.remove();
        panel.dataset.hostIntroFinished = "";
        delete panel.dataset.hostIntroPlaying;
        for (const gauge of gauges) delete gauge.dataset.hostIntroArrived;
    }
};
