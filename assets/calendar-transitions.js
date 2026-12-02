(() => {
    const root = document.documentElement;
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    let active;
    let generation = 0;

    async function canAnimate(element) {
        if (!element || motion.matches || !document.startViewTransition) return false;
        const request = ++generation;
        if (active) {
            active.cancel();
            await active.finished;
        }
        return request === generation && element.isConnected && !motion.matches;
    }

    function prepareTransition({ target, attributes, updated, className, direction, nameParts }) {
        return new Promise(ready => {
            const named = new Set();
            const name = (element, transitionName, transitionClass = "") => {
                if (!element) return;
                element.style.viewTransitionName = transitionName;
                element.style.viewTransitionClass = transitionClass;
                named.add(element);
            };
            root.classList.add(className);
            if (direction) root.dataset.calendarSlide = direction;
            nameParts(name);

            let release;
            const transition = document.startViewTransition(() => new Promise(rendered => {
                const observer = new MutationObserver(() => {
                    if (!updated()) return;
                    nameParts(name);
                    release();
                });
                // Release the snapshot if navigation cancels the render that was meant to update it.
                const timeout = setTimeout(() => {
                    transition.skipTransition();
                    release();
                }, 650);
                release = () => {
                    observer.disconnect();
                    clearTimeout(timeout);
                    rendered();
                };
                observer.observe(target, {
                    attributes: true,
                    attributeFilter: attributes,
                });
                ready();
            }));
            transition.ready.catch(() => {});
            const finished = transition.finished.catch(() => {}).finally(() => {
                root.classList.remove(className);
                delete root.dataset.calendarSlide;
                for (const element of named) {
                    element.style.viewTransitionName = "";
                    element.style.viewTransitionClass = "";
                }
                active = undefined;
            });
            active = {
                finished,
                cancel() {
                    transition.skipTransition();
                    release?.();
                },
            };
        });
    }

    window.lavemillPrepareCalendarGrid = async (mode, period, dates) => {
        const grid = document.getElementById("calendar-period-grid");
        if (!await canAnimate(grid)) return;

        const layoutChange = grid.dataset.calendarMode !== mode;
        const oldPeriod = grid.dataset.calendarPeriod;
        if (!layoutChange && oldPeriod === period) return;

        const shared = new Set();
        const dateLabels = "[data-calendar-date]";
        if (layoutChange) {
            const incoming = new Set(dates);
            for (const label of grid.querySelectorAll(dateLabels)) {
                if (incoming.has(label.dataset.calendarDate)) shared.add(label.dataset.calendarDate);
            }
        }
        const direction = period < oldPeriod ? "backward" : "forward";
        return prepareTransition({
            target: grid,
            attributes: ["data-calendar-mode", "data-calendar-period"],
            updated: () => grid.dataset.calendarMode === mode && grid.dataset.calendarPeriod === period,
            className: "calendar-grid-transition",
            direction: layoutChange ? undefined : direction,
            nameParts(name) {
                name(grid, "calendar-grid");
                if (!layoutChange) return;
                for (const label of grid.querySelectorAll(dateLabels)) {
                    const date = label.dataset.calendarDate;
                    if (shared.has(date)) name(label, `calendar-date-${date}`, "calendar-transition-date");
                }
            },
        });
    };

    window.lavemillPrepareCalendarManagement = async open => {
        const connections = document.getElementById("calendar-connections");
        const content = document.getElementById("calendar-period-content");
        if (!connections || !content) return;

        if (!open && connections.contains(document.activeElement)) {
            document.querySelector('[aria-controls="calendar-connections"]')?.focus({ preventScroll: true });
        }
        if (!await canAnimate(connections) || connections.hidden === !open) return;

        return prepareTransition({
            target: connections,
            attributes: ["hidden"],
            updated: () => connections.hidden === !open,
            className: "calendar-management-transition",
            nameParts(name) {
                name(content, "calendar-content");
                const [google, outlook] = connections.querySelectorAll(".calendar-settings");
                name(google, "calendar-google-card");
                name(outlook, "calendar-outlook-card");
            },
        });
    };
})();
