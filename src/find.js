// Barre de recherche intégrée à la page. Ce script est injecté par `find.rs`
// via `evaluate_script` et remplace l'ancienne fenêtre Slint séparée.
(() => {
    'use strict';

    const CONFIG = __SIMULNAVIGATOR_FIND_CONFIG__;
    const HOST_ID = '__simulnavigator_find__';
    const STYLE_ID = '__simulnavigator_find_style__';
    const HIGHLIGHT_ALL = 'simulnavigator-find-all';
    const HIGHLIGHT_ACTIVE = 'simulnavigator-find-active';
    const MAX_MATCHES = 5000;

    const previousHost = document.getElementById(HOST_ID);
    if (previousHost && previousHost.__simulnavigatorFind) {
        previousHost.__simulnavigatorFind.open(CONFIG);
        return true;
    }

    const SKIP_TAGS = new Set([
        'SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'TEXTAREA', 'SELECT', 'OPTION', 'SVG',
    ]);
    const BLOCK_TAGS = new Set([
        'ADDRESS', 'ARTICLE', 'ASIDE', 'BLOCKQUOTE', 'BUTTON', 'CAPTION', 'DD', 'DETAILS',
        'DIALOG', 'DIV', 'DL', 'DT', 'FIELDSET', 'FIGCAPTION', 'FIGURE', 'FOOTER', 'FORM',
        'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'HEADER', 'HR', 'LEGEND', 'LI', 'MAIN', 'NAV',
        'OL', 'P', 'PRE', 'SECTION', 'SUMMARY', 'TABLE', 'TBODY', 'TD', 'TFOOT', 'TH',
        'THEAD', 'TR', 'UL',
    ]);

    const SHADOW_CSS = `
        :host { all: initial; }
        .bar {
            all: initial;
            box-sizing: border-box;
            display: flex;
            align-items: center;
            gap: 2px;
            width: 366px;
            max-width: calc(100vw - 24px);
            height: 42px;
            padding: 0 5px 0 12px;
            border-radius: 21px;
            border: 1px solid var(--snav-border);
            background: var(--snav-surface);
            color: var(--snav-foreground);
            box-shadow: 0 12px 32px rgba(0, 0, 0, 0.30), inset 0 1px 0 rgba(255, 255, 255, 0.10);
            font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
            font-size: 13px;
            line-height: 1;
            direction: ltr;
            text-align: left;
            transition: border-color 140ms ease, box-shadow 140ms ease;
        }
        .bar.light { box-shadow: none; transition: none; }
        .bar:focus-within {
            border-color: var(--snav-accent);
            box-shadow: 0 0 0 2px var(--snav-accent-soft), 0 12px 32px rgba(0, 0, 0, 0.30);
        }
        .bar.light:focus-within { box-shadow: 0 0 0 2px var(--snav-accent-soft); }
        .search-icon {
            width: 16px;
            height: 16px;
            flex: none;
            margin-right: 7px;
            color: var(--snav-muted);
        }
        .query {
            all: initial;
            flex: 1 1 auto;
            min-width: 0;
            height: 30px;
            padding: 0;
            border: 0;
            outline: none;
            background: transparent;
            color: var(--snav-foreground);
            caret-color: var(--snav-accent);
            font-family: inherit;
            font-size: 13px;
            line-height: 30px;
        }
        .query::placeholder { color: var(--snav-muted); opacity: 1; }
        .query::selection { background: var(--snav-accent-soft); }
        .count {
            flex: none;
            min-width: 52px;
            padding: 0 7px 0 8px;
            color: var(--snav-muted);
            font-size: 12px;
            font-variant-numeric: tabular-nums;
            text-align: right;
            white-space: nowrap;
            user-select: none;
        }
        .separator {
            flex: none;
            width: 1px;
            height: 18px;
            margin: 0 3px;
            background: var(--snav-border);
        }
        .button {
            all: initial;
            box-sizing: border-box;
            flex: none;
            width: 30px;
            height: 30px;
            display: inline-flex;
            align-items: center;
            justify-content: center;
            border-radius: 50%;
            color: var(--snav-foreground);
            cursor: pointer;
            transition: background-color 120ms ease;
        }
        .bar.light .button { transition: none; }
        .button:hover { background: var(--snav-hover); }
        .button:active { background: var(--snav-accent-soft); }
        .button:focus-visible { outline: 2px solid var(--snav-accent); outline-offset: -2px; }
        .button:disabled { opacity: 0.35; cursor: default; background: transparent; }
        .button svg { width: 16px; height: 16px; display: block; }
    `;

    const state = {
        open: false,
        matches: [],
        current: -1,
        capped: false,
        dirty: false,
        timer: 0,
        previousFocus: null,
    };

    const host = document.createElement('div');
    host.id = HOST_ID;
    host.setAttribute('data-simulnavigator', 'find');
    host.style.cssText = 'all: initial !important; position: fixed !important; top: 12px !important;' +
        ' right: 16px !important; left: auto !important; bottom: auto !important; width: auto !important;' +
        ' height: auto !important; z-index: 2147483647 !important; display: none; pointer-events: auto !important;';
    const shadow = host.attachShadow({ mode: 'open' });
    try {
        const sheet = new CSSStyleSheet();
        sheet.replaceSync(SHADOW_CSS);
        shadow.adoptedStyleSheets = [sheet];
    } catch (error) {
        const style = document.createElement('style');
        style.textContent = SHADOW_CSS;
        shadow.appendChild(style);
    }

    const makeIcon = (paths, size, strokeWidth) => {
        const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
        svg.setAttribute('class', '');
        svg.setAttribute('viewBox', '0 0 24 24');
        svg.setAttribute('width', size);
        svg.setAttribute('height', size);
        svg.setAttribute('fill', 'none');
        svg.setAttribute('stroke', 'currentColor');
        svg.setAttribute('stroke-width', strokeWidth);
        svg.setAttribute('stroke-linecap', 'round');
        svg.setAttribute('stroke-linejoin', 'round');
        svg.setAttribute('aria-hidden', 'true');
        for (const d of paths) {
            const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
            path.setAttribute('d', d);
            svg.appendChild(path);
        }
        return svg;
    };

    const bar = document.createElement('div');
    bar.className = 'bar';
    bar.setAttribute('role', 'search');
    bar.setAttribute('aria-label', 'Rechercher dans la page');

    const searchIcon = makeIcon(
        ['M18 11a7 7 0 1 1-14 0 7 7 0 0 1 14 0', 'm20 20-3.5-3.5'],
        '16',
        '2'
    );
    searchIcon.setAttribute('class', 'search-icon');

    const input = document.createElement('input');
    input.className = 'query';
    input.type = 'text';
    input.placeholder = 'Rechercher dans la page';
    input.setAttribute('aria-label', 'Rechercher dans la page');
    input.setAttribute('spellcheck', 'false');
    input.setAttribute('autocomplete', 'off');
    input.setAttribute('autocapitalize', 'off');
    input.setAttribute('autocorrect', 'off');

    const count = document.createElement('span');
    count.className = 'count';
    count.setAttribute('role', 'status');
    count.setAttribute('aria-live', 'polite');

    const separator = document.createElement('span');
    separator.className = 'separator';
    separator.setAttribute('aria-hidden', 'true');

    const makeButton = (className, label, title, paths) => {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'button ' + className;
        button.setAttribute('aria-label', label);
        button.title = title;
        button.appendChild(makeIcon(paths, '16', '2.2'));
        return button;
    };
    const previousButton = makeButton(
        'prev',
        'Occurrence précédente',
        'Précédent (Maj+Entrée)',
        ['m18 15-6-6-6 6']
    );
    const nextButton = makeButton(
        'next',
        'Occurrence suivante',
        'Suivant (Entrée)',
        ['m6 9 6 6 6-6']
    );
    const closeButton = makeButton(
        'close',
        'Fermer la recherche',
        'Fermer (Échap)',
        ['M18 6 6 18', 'M6 6l12 12']
    );

    bar.append(searchIcon, input, count, separator, previousButton, nextButton, closeButton);
    shadow.appendChild(bar);

    let highlightSheet = null;

    const installHighlightStyles = (config) => {
        const css =
            `::highlight(${HIGHLIGHT_ALL}) { background-color: ${config.accent_soft}; }\n` +
            `::highlight(${HIGHLIGHT_ACTIVE}) { background-color: ${config.accent_strong}; color: ${config.accent_text}; }`;
        try {
            if (!highlightSheet) highlightSheet = new CSSStyleSheet();
            highlightSheet.replaceSync(css);
            if (!document.adoptedStyleSheets.includes(highlightSheet)) {
                document.adoptedStyleSheets = [...document.adoptedStyleSheets, highlightSheet];
            }
        } catch (error) {
            let style = document.getElementById(STYLE_ID);
            if (!style) {
                style = document.createElement('style');
                style.id = STYLE_ID;
                (document.head || document.documentElement).appendChild(style);
            }
            style.textContent = css;
        }
    };

    const applyTheme = (config) => {
        const style = bar.style;
        style.setProperty('--snav-surface', config.surface);
        style.setProperty('--snav-foreground', config.foreground);
        style.setProperty('--snav-muted', config.muted);
        style.setProperty('--snav-accent', config.accent);
        style.setProperty('--snav-accent-soft', config.accent_soft);
        style.setProperty('--snav-border', config.border);
        style.setProperty('--snav-hover', config.hover);
        bar.classList.toggle('light', !!config.lightweight);
        installHighlightStyles(config);
    };

    const escapeRegex = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

    const collectSegments = () => {
        const parts = [];
        const nodes = [];
        let length = 0;
        let endsWithSeparator = true;
        const separator = () => {
            if (!endsWithSeparator) {
                parts.push('\n');
                length += 1;
                endsWithSeparator = true;
            }
        };
        const isHidden = (element) => {
            if (element.hidden) return true;
            try {
                if (typeof element.checkVisibility === 'function' &&
                    !element.checkVisibility({ checkVisibilityCSS: true })) {
                    return true;
                }
            } catch (error) {}
            return false;
        };
        const visit = (node) => {
            if (node.nodeType === Node.TEXT_NODE) {
                const data = node.data;
                if (!data) return;
                nodes.push({ node, start: length, end: length + data.length });
                parts.push(data);
                length += data.length;
                endsWithSeparator = false;
                return;
            }
            if (node.nodeType !== Node.ELEMENT_NODE) return;
            const tag = node.tagName.toUpperCase();
            if (tag === 'BR') {
                separator();
                return;
            }
            if (SKIP_TAGS.has(tag)) return;
            if (node.id === HOST_ID) return;
            if (isHidden(node)) return;
            const block = BLOCK_TAGS.has(tag);
            if (block) separator();
            for (let child = node.firstChild; child; child = child.nextSibling) visit(child);
            if (block) separator();
        };
        const root = document.body || document.documentElement;
        if (root) visit(root);
        return { text: parts.join(''), nodes };
    };

    const locate = (nodes, offset) => {
        let low = 0;
        let high = nodes.length - 1;
        while (low <= high) {
            const middle = (low + high) >> 1;
            const entry = nodes[middle];
            if (offset < entry.start) high = middle - 1;
            else if (offset >= entry.end) low = middle + 1;
            else return entry;
        }
        return null;
    };

    const hasHighlightSupport = () =>
        typeof Highlight === 'function' && typeof CSS !== 'undefined' && !!CSS.highlights;

    const refreshHighlights = () => {
        const active = state.current >= 0 ? state.matches[state.current] : null;
        if (hasHighlightSupport()) {
            if (state.matches.length === 0) {
                CSS.highlights.delete(HIGHLIGHT_ALL);
                CSS.highlights.delete(HIGHLIGHT_ACTIVE);
            } else {
                CSS.highlights.set(HIGHLIGHT_ALL, new Highlight(...state.matches));
                if (active) {
                    const activeHighlight = new Highlight(active);
                    activeHighlight.priority = 1;
                    CSS.highlights.set(HIGHLIGHT_ACTIVE, activeHighlight);
                } else {
                    CSS.highlights.delete(HIGHLIGHT_ACTIVE);
                }
            }
            return;
        }
        const selection = window.getSelection();
        if (!selection) return;
        if (active) {
            selection.removeAllRanges();
            selection.addRange(active);
        } else if (state.open) {
            selection.removeAllRanges();
        }
    };

    const reveal = (range) => {
        if (!range) return;
        const rectOf = () => {
            const rects = range.getClientRects();
            return rects.length ? rects[0] : range.getBoundingClientRect();
        };
        let match = rectOf();
        if (!match || (!match.width && !match.height)) return;
        let element = range.startContainer.nodeType === Node.ELEMENT_NODE
            ? range.startContainer
            : range.startContainer.parentElement;
        for (; element && element !== document.body && element !== document.documentElement;
             element = element.parentElement) {
            const style = getComputedStyle(element);
            const bounds = element.getBoundingClientRect();
            match = rectOf();
            if (/(auto|scroll|hidden)/.test(style.overflowY) &&
                element.scrollHeight > element.clientHeight &&
                (match.top < bounds.top + element.clientTop ||
                 match.bottom > bounds.top + element.clientTop + element.clientHeight)) {
                element.scrollTop += match.top - bounds.top - element.clientTop -
                    (element.clientHeight - match.height) / 2;
            }
            if (/(auto|scroll|hidden)/.test(style.overflowX) &&
                element.scrollWidth > element.clientWidth) {
                match = rectOf();
                if (match.left < bounds.left) element.scrollLeft += match.left - bounds.left;
                else if (match.right > bounds.right) element.scrollLeft += match.right - bounds.right;
            }
        }
        match = rectOf();
        if (match.top < 0 || match.bottom > window.innerHeight ||
            match.left < 0 || match.right > window.innerWidth) {
            window.scrollBy({
                top: match.top - (window.innerHeight - match.height) / 2,
                left: match.left < 0 ? match.left
                    : match.right > window.innerWidth ? match.right - window.innerWidth : 0,
                behavior: 'instant',
            });
        }
    };

    const updateStatus = () => {
        if (!input.value) {
            count.textContent = '';
        } else if (state.matches.length === 0) {
            count.textContent = 'Aucun';
        } else {
            count.textContent = `${state.current + 1} / ${state.matches.length}${state.capped ? '+' : ''}`;
        }
        const disabled = state.matches.length === 0;
        previousButton.disabled = disabled;
        nextButton.disabled = disabled;
    };

    const initialIndex = () => {
        const selection = window.getSelection();
        if (selection && selection.rangeCount > 0 && !selection.isCollapsed) {
            const anchor = selection.getRangeAt(0);
            if (anchor.commonAncestorContainer && anchor.commonAncestorContainer.isConnected) {
                const after = state.matches.findIndex((range) => {
                    try {
                        return range.compareBoundaryPoints(Range.START_TO_START, anchor) >= 0;
                    } catch (error) {
                        return false;
                    }
                });
                if (after >= 0) return after;
            }
        }
        const visible = state.matches.findIndex((range) => {
            const rect = range.getBoundingClientRect();
            return rect && rect.bottom >= 0 && rect.top <= window.innerHeight;
        });
        return visible >= 0 ? visible : 0;
    };

    const setCurrent = (index, shouldReveal) => {
        if (state.matches.length === 0) return;
        const total = state.matches.length;
        state.current = ((index % total) + total) % total;
        updateStatus();
        refreshHighlights();
        if (shouldReveal) reveal(state.matches[state.current]);
    };

    const runSearch = () => {
        state.dirty = false;
        state.matches = [];
        state.capped = false;
        state.current = -1;
        const query = input.value;
        if (!query) {
            updateStatus();
            refreshHighlights();
            return;
        }
        const segments = collectSegments();
        const regex = new RegExp(escapeRegex(query), 'gi');
        let found;
        while ((found = regex.exec(segments.text)) !== null) {
            const start = found.index;
            const end = start + found[0].length;
            if (end === start) {
                regex.lastIndex += 1;
                continue;
            }
            const first = locate(segments.nodes, start);
            const last = locate(segments.nodes, end - 1);
            if (first && last) {
                try {
                    const range = document.createRange();
                    range.setStart(first.node, start - first.start);
                    range.setEnd(last.node, end - last.start);
                    state.matches.push(range);
                } catch (error) {}
            }
            if (state.matches.length >= MAX_MATCHES) {
                state.capped = true;
                break;
            }
        }
        if (state.matches.length === 0) {
            updateStatus();
            refreshHighlights();
            return;
        }
        const start = initialIndex();
        state.current = start;
        updateStatus();
        refreshHighlights();
        reveal(state.matches[state.current]);
    };

    const flushSearch = () => {
        if (state.timer) {
            window.clearTimeout(state.timer);
            state.timer = 0;
        }
        if (state.dirty) runSearch();
    };

    input.addEventListener('input', (event) => {
        event.stopPropagation();
        state.dirty = true;
        if (state.timer) window.clearTimeout(state.timer);
        state.timer = window.setTimeout(() => {
            state.timer = 0;
            runSearch();
        }, 70);
    });

    input.addEventListener('keydown', (event) => {
        event.stopPropagation();
        if (event.key === 'Enter') {
            event.preventDefault();
            const wasDirty = state.dirty;
            flushSearch();
            if (!wasDirty && state.matches.length > 0) {
                setCurrent(state.current + (event.shiftKey ? -1 : 1), true);
            }
        } else if (event.key === 'Escape') {
            event.preventDefault();
            close();
        }
    });
    input.addEventListener('keyup', (event) => event.stopPropagation());

    previousButton.addEventListener('click', () => {
        flushSearch();
        if (state.matches.length > 0) setCurrent(state.current - 1, true);
    });
    nextButton.addEventListener('click', () => {
        flushSearch();
        if (state.matches.length > 0) setCurrent(state.current + 1, true);
    });
    closeButton.addEventListener('click', () => close());

    bar.addEventListener('keydown', (event) => event.stopPropagation());
    bar.addEventListener('keyup', (event) => event.stopPropagation());
    for (const type of ['pointerdown', 'mousedown', 'mouseup', 'click', 'dblclick', 'contextmenu']) {
        bar.addEventListener(type, (event) => event.stopPropagation());
    }

    const open = (config) => {
        applyTheme(config);
        host.style.setProperty('display', 'block', 'important');
        const firstOpen = !state.open;
        state.open = true;
        if (firstOpen) {
            state.previousFocus = document.activeElement instanceof HTMLElement
                ? document.activeElement
                : null;
            if (state.timer) {
                window.clearTimeout(state.timer);
                state.timer = 0;
            }
            state.dirty = false;
        }
        try {
            input.focus({ preventScroll: true });
        } catch (error) {
            input.focus();
        }
        input.select();
    };

    const close = () => {
        if (!state.open) return;
        state.open = false;
        if (state.timer) {
            window.clearTimeout(state.timer);
            state.timer = 0;
        }
        state.dirty = false;
        host.style.setProperty('display', 'none', 'important');
        state.matches = [];
        state.current = -1;
        state.capped = false;
        input.value = '';
        count.textContent = '';
        if (hasHighlightSupport()) {
            CSS.highlights.delete(HIGHLIGHT_ALL);
            CSS.highlights.delete(HIGHLIGHT_ACTIVE);
        } else {
            const selection = window.getSelection();
            if (selection) selection.removeAllRanges();
        }
        const previousFocus = state.previousFocus;
        state.previousFocus = null;
        if (previousFocus && previousFocus.isConnected &&
            typeof previousFocus.focus === 'function') {
            try {
                previousFocus.focus({ preventScroll: true });
            } catch (error) {
                try {
                    previousFocus.focus();
                } catch (ignored) {}
            }
        }
    };

    host.__simulnavigatorFind = { open, close };
    (document.body || document.documentElement).appendChild(host);
    open(CONFIG);
    return true;
})();
