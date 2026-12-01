window.lavemillIntroduceHostStats = async (headingId) => {
    const panel = document.getElementById(headingId)?.closest(".host-stats-panel");
    const overview = panel?.closest(".home-overview");
    const loader = panel?.querySelector(".host-loader");
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    if (!loader?.animate || !overview || motion.matches || overview.hasAttribute("data-focus-animating")) return;

    const compact = overview.dataset.focus === "activity";
    const gauges = [...panel.querySelectorAll("button.host-capacity-ring")];
    const size = loader.offsetWidth;
    if (!gauges.length || !size) return;

    const bounds = panel.getBoundingClientRect();
    const start = loader.parentElement.getBoundingClientRect();
    const rotation = getComputedStyle(loader).transform;
    const matrix = rotation === "none" ? new DOMMatrix() : new DOMMatrix(rotation);
    let angle = (Math.atan2(matrix.b, matrix.a) * 180 / Math.PI + 360) % 360;
    let from = { x: start.left + start.width / 2, y: start.top + start.height / 2, width: size, height: size };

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
        return `translate(${x}px, ${y}px) scale(${point.width / size}, ${point.height / size}) rotate(${rotation}deg)`;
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
            const strokeHeight = compact ? Number.parseFloat(getComputedStyle(gauge, "::before").height) : target.height;
            const to = {
                x: target.left + target.width / 2,
                y: target.top + target.height / 2,
                width: target.width,
                height: strokeHeight || target.height,
            };
            // Add a turn to the nearest upright angle so every flight visibly spins.
            const landingAngle = Math.round(angle / 360) * 360 + 360;
            const flight = [{ transform: transform(from, angle) }];
            if (compact) {
                const midpointOffset = 0.6;
                const midpoint = {
                    x: (from.x + to.x) / 2,
                    y: (from.y + to.y) / 2,
                    width: size,
                    height: size,
                };
                flight.push({
                    offset: midpointOffset,
                    transform: transform(midpoint, angle + (landingAngle - angle) * midpointOffset),
                });
            }
            flight.push({ transform: transform(to, landingAngle) });
            copy.hidden = false;
            await animate(copy, flight, { duration: 230, easing: "cubic-bezier(0.35, 0, 0.22, 1)", fill: "both" });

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
