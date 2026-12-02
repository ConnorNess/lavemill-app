(() => {
    const root = document.documentElement;
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    let active;
    let generation = 0;

    window.lavemillPrepareCalendarGrid = async (mode, period, dates) => {
        const grid = document.getElementById("calendar-period-grid");
        if (!grid || motion.matches || !document.startViewTransition) return;

        const request = ++generation;
        if (active) {
            active.cancel();
            await active.finished;
        }
        if (request !== generation || !grid.isConnected) return;

        const layoutChange = grid.dataset.calendarMode !== mode;
        const oldPeriod = grid.dataset.calendarPeriod;
        if (!layoutChange && oldPeriod === period) return;

        const direction = period < oldPeriod ? "backward" : "forward";
        const incoming = new Set(layoutChange ? dates : []);
        const shared = new Set(Array.from(grid.querySelectorAll("[data-calendar-date]"))
            .map(label => label.dataset.calendarDate)
            .filter(date => incoming.has(date)));
        const named = new Set();
        const nameDates = () => {
            for (const label of grid.querySelectorAll("[data-calendar-date]")) {
                const date = label.dataset.calendarDate;
                if (!shared.has(date)) continue;
                label.style.viewTransitionName = `calendar-date-${date}`;
                label.style.viewTransitionClass = "calendar-transition-date";
                named.add(label);
            }
        };

        await new Promise(ready => {
            root.classList.add("calendar-grid-transition");
            if (!layoutChange) root.dataset.calendarSlide = direction;
            grid.style.viewTransitionName = "calendar-grid";
            nameDates();

            let release;
            const transition = document.startViewTransition(() => new Promise(updated => {
                const observer = new MutationObserver(() => {
                    if (grid.dataset.calendarMode !== mode || grid.dataset.calendarPeriod !== period) return;
                    nameDates();
                    release();
                });
                const timeout = setTimeout(() => {
                    transition.skipTransition();
                    release();
                }, 650);
                release = () => {
                    observer.disconnect();
                    clearTimeout(timeout);
                    updated();
                };
                observer.observe(grid, {
                    attributes: true,
                    attributeFilter: ["data-calendar-mode", "data-calendar-period"],
                });
                ready();
            }));
            transition.ready.catch(() => {});
            const finished = transition.finished.catch(() => {}).finally(() => {
                root.classList.remove("calendar-grid-transition");
                delete root.dataset.calendarSlide;
                grid.style.viewTransitionName = "";
                for (const label of named) {
                    label.style.viewTransitionName = "";
                    label.style.viewTransitionClass = "";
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
    };
})();
