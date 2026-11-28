(() => {
    const root = document.documentElement;
    const activeClass = "home-card-transition";
    const returnClass = "home-card-return";
    const deckClass = "home-card-deck";
    const pageSelector = "main#main[data-navigation-page]";
    const headerSelector = ".site-header";
    const panelName = "navigation-panel";
    const sceneName = "navigation-scene";
    let stopActiveTransition;
    const anchorSelector = (path) => `[data-navigation-anchor="${CSS.escape(path)}"]`;
    const canAnimate = () => document.startViewTransition &&
        !matchMedia("(prefers-reduced-motion: reduce)").matches;
    const findCard = (home, path) => home.querySelector(anchorSelector(path))?.closest(".dashboard-card");
    const findHeaderAnchor = (path) => document.querySelector(headerSelector)
        ?.querySelector(anchorSelector(path));
    const isVisible = (element) => {
        if (!element) return false;
        const { top, bottom, left, right } = element.getBoundingClientRect();
        return bottom > 0 && top < root.clientHeight && right > 0 && left < root.clientWidth;
    };

    const incomingSelector = (panel) => `${pageSelector}[data-navigation-page="${CSS.escape(panel)}"]`;
    const restoreScroll = ([left, top]) => window.scrollTo({ left, top, behavior: "instant" });
    const focusPage = (page) => page.focus({ preventScroll: true });
    const afterMount = (panel, update) => {
        const finish = () => {
            observer.disconnect();
            clearTimeout(timeout);
        };
        const detect = () => {
            const page = document.querySelector(incomingSelector(panel));
            if (!page) return;
            finish();
            update(page);
        };
        const observer = new MutationObserver(detect);
        observer.observe(document.body, {
            childList: true, subtree: true, attributes: true,
            attributeFilter: ["data-navigation-page"],
        });
        const timeout = setTimeout(finish, 1000);
        detect();
    };

    window.lavemillStopTransition = () => stopActiveTransition?.();
    window.lavemillNavigate = async (to, navigate, { replacing = false, blocked, savedScroll, skip } = {}) => {
        if (root.classList.contains(activeClass)) {
            if (replacing) {
                stopActiveTransition?.();
                navigate();
                afterMount(to, (page) => {
                    restoreScroll(savedScroll ?? [0, 0]);
                    focusPage(page);
                });
            } else blocked?.();
            return;
        }

        const outgoingPage = document.querySelector(pageSelector);
        const from = outgoingPage?.dataset.navigationPage;
        if (from === to) {
            navigate();
            if (savedScroll) restoreScroll(savedScroll);
            return;
        }
        if (!from || skip || !canAnimate()) {
            navigate();
            afterMount(to, (page) => {
                restoreScroll(savedScroll ?? [0, 0]);
                focusPage(page);
            });
            return;
        }

        const returning = to === "/" || outgoingPage.dataset.navigationParent === to;
        const launchCard = from === "/" ? findCard(outgoingPage, to) : null;
        const launchAnchor = returning ? null :
            outgoingPage.querySelector(anchorSelector(to)) ?? findHeaderAnchor(to);
        const outgoingPanel = launchCard ?? (isVisible(launchAnchor) ? launchAnchor : outgoingPage);
        const namedElements = new Map();
        const nameElement = (element, name) => {
            if (!namedElements.has(element)) namedElements.set(element, element.style.viewTransitionName);
            element.style.viewTransitionName = name;
        };
        const nameDeck = (selected) => {
            const cards = Array.from(selected.parentElement.querySelectorAll(":scope > .dashboard-card"));
            const selectedIndex = cards.indexOf(selected);
            for (const [index, card] of cards.entries()) {
                const offset = index - selectedIndex;
                if (offset === 0) continue;

                const before = offset < 0;
                const direction = before ? "before" : "after";
                const delayed = before ? index > 0 : offset === 1;
                nameElement(card, `dashboard-card-${direction}${delayed ? "-delayed" : ""}`);
            }
            root.classList.add(deckClass);
        };
        let navigated = false;
        let cancelled = false;
        let finishUpdate;
        const navigateOnce = () => {
            if (navigated || cancelled) return;
            navigated = true;
            navigate();
        };

        root.classList.add(activeClass);
        root.classList.toggle(returnClass, returning);
        try {
            nameElement(outgoingPanel, panelName);
            if (outgoingPanel !== outgoingPage) nameElement(outgoingPage, sceneName);
            if (launchCard) nameDeck(launchCard);

            const transition = document.startViewTransition(() => new Promise((resolve) => {
                if (cancelled) {
                    resolve();
                    return;
                }
                const finish = () => {
                    observer.disconnect();
                    clearTimeout(timeout);
                    finishUpdate = null;
                    resolve();
                };
                const findPage = () => {
                    const incomingPage = document.querySelector(incomingSelector(to));
                    if (!incomingPage) return;
                    // Animation frames pause before the incoming snapshot.
                    restoreScroll(savedScroll ?? [0, 0]);
                    focusPage(incomingPage);

                    const landingCard = to === "/" ? findCard(incomingPage, from) : null;
                    const section = from.split("/", 2).join("/");
                    const landingAnchor = to === "/" ? findHeaderAnchor(section) :
                        incomingPage.querySelector(anchorSelector(from));
                    const anchor = landingCard ?? landingAnchor;
                    const useAnchor = returning && anchor && (!savedScroll || isVisible(anchor));
                    const incomingPanel = useAnchor ? anchor : incomingPage;
                    if (incomingPanel !== incomingPage) {
                        if (!savedScroll) {
                            incomingPanel.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "instant" });
                        }
                        nameElement(incomingPage, sceneName);
                    }
                    nameElement(incomingPanel, panelName);
                    if (incomingPanel === landingCard) nameDeck(landingCard);
                    finish();
                };
                const observer = new MutationObserver(findPage);
                observer.observe(document.body, {
                    childList: true, subtree: true, attributes: true,
                    attributeFilter: ["data-navigation-page"],
                });
                const timeout = setTimeout(() => {
                    transition.skipTransition();
                    finish();
                }, 450);
                finishUpdate = finish;
                navigateOnce();
                findPage();
            }));
            stopActiveTransition = () => {
                cancelled = true;
                if (!navigated) blocked?.();
                transition.skipTransition();
                finishUpdate?.();
            };
            transition.ready.catch(() => {});
            await transition.finished;
        } catch {
            navigateOnce();
        } finally {
            stopActiveTransition = null;
            root.classList.remove(activeClass, returnClass, deckClass);
            for (const [element, name] of namedElements) element.style.viewTransitionName = name;
        }
    };
})();
