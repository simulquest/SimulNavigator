// Ce helper est exécuté uniquement sur action explicite, dans la page principale.
function findLoginFields() {
    if (window.top !== window) return null;
    const visible = input => !input.disabled && !input.readOnly && input.getClientRects().length > 0 &&
        getComputedStyle(input).visibility !== 'hidden' && getComputedStyle(input).display !== 'none';
    const passwords = Array.from(document.querySelectorAll('input[type="password"]')).filter(visible);
    const groups = Array.from(new Set(passwords.map(input => input.form || document)));
    const candidates = [];
    for (const group of groups) {
        const pass = passwords.filter(input => (input.form || document) === group);
        if (pass.length === 0) continue;
        // Formulaires d'inscription : le premier mot de passe est le secret,
        // les suivants sont en général sa confirmation. `new-password` est
        // accepté pour pouvoir enregistrer un compte nouvellement créé.
        const primary = pass[0];
        if (/one-time-code/.test(primary.autocomplete)) continue;
        // Ne jamais remplir un formulaire qui transmet les secrets à une autre origine.
        if (group !== document && new URL(group.action || location.href, location.href).origin !== location.origin) continue;
        if (group !== document && Array.from(group.elements).some(element =>
            element.hasAttribute('formaction') && new URL(element.getAttribute('formaction'), location.href).origin !== location.origin)) continue;
        const inputs = Array.from(group === document ? document.querySelectorAll('input') : group.elements)
            .filter(input => input instanceof HTMLInputElement && visible(input) &&
                ['text', 'email', 'tel'].includes(input.type) && !/one-time-code/.test(input.autocomplete) &&
                (input.form || document) === group && (input.compareDocumentPosition(primary) & Node.DOCUMENT_POSITION_FOLLOWING));
        const named = inputs.filter(input => /(^|\s)username(\s|$)/.test(input.autocomplete));
        const emails = inputs.filter(input => input.type === 'email');
        const username = named.length === 1 ? named[0] : emails.length === 1 ? emails[0] : inputs.length === 1 ? inputs[0] : null;
        if (username) candidates.push({username, password: primary});
    }
    return candidates.length === 1 ? candidates[0] : null;
}
