// Exemple V1 (mode « events ») : compteur d'onglets, bouton et commandes.
export function activate(ctx) {
  const labelFor = (count) => (count > 1 ? count + " onglets" : count + " onglet");

  const refresh = () => {
    const count = ctx.tabs.count();
    ctx.ui.set("toolbar.compteur", {
      text: labelFor(count),
      enabled: count > 1,
    });
    ctx.ui.set("home.compteur-onglets", {
      text: "Onglets ouverts : " + count,
    });
  };

  ctx.commands.register("onglets.suivant", () => {
    const tabs = ctx.tabs.list();
    if (tabs.length < 2) return;
    const index = tabs.findIndex((tab) => tab.active);
    const next = tabs[(index + 1) % tabs.length];
    ctx.tabs.select(next.id);
  });

  ctx.commands.register("onglets.fermer", () => {
    const tabs = ctx.tabs.list();
    const active = tabs.find((tab) => tab.active);
    if (!active) return;
    if (tabs.length <= 1) {
      ctx.log.info("Impossible de fermer le dernier onglet.");
      return;
    }
    ctx.tabs.close(active.id);
  });

  ctx.events.on("ready", () => {
    refresh();
    ctx.log.info("Onglets actifs prêt : " + ctx.tabs.count() + " onglet(s).");
  });
  ctx.events.on("tabs.changed", refresh);
  ctx.events.on("tab.closed", () => ctx.log.info("Un onglet a été fermé."));

  // Le JSON fixe l'état initial ; `ready` corrige ensuite le compteur.
  refresh();
}

export function deactivate() {
  // Aucun nettoyage nécessaire : le worker et ses gestionnaires sont libérés.
}
