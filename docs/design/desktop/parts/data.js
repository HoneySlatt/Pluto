// The content every direction shows: invented, but true to how Pluto is used. Only the four sources on
// Pluto's haze are real. A state is one among: waits, works, failed, unread, rest (docs/mobile.md).
const now = Date.now(), ago = (s) => now - s * 1000;
const PROJECTS = { pluto: ["Pluto", 75], uwui: ["uwui", 200], opium: ["Opium", 350], slime: ["SlimeEngine", 160], slatty: ["Slatty", 255], nixos: ["NixOS", 230] };
const AGENTS = { claude: ["Claude Code", "Opus 5.6", "claude"], codex: ["Codex", "GPT-6.3", "openai"], opencode: ["OpenCode", "DeepSeek V4.1", "opencode"], grok: ["Grok Build", "Grok 5", "provider-grok"] };
// id, title, project, agent, state, seconds, what the row says: the live line, the request, or the answer in a sentence
const T = [
  ["t2", "Publier la branche a2-timeline", "pluto", "codex", "waits", 260, "Wants to push to origin"],
  ["t3", "Trier les chansons sans tenir compte des accents", "opium", "claude", "waits", 840, "Asks where « É » goes"],
  ["t4", "Brave search for agents that have none", "pluto", "opencode", "waits", 1500, "Needs a key: BRAVE_SEARCH_API_KEY"],
  ["t5", "Audit of stage A", "pluto", "claude", "waits", 95, "A subagent wants to delete a folder"],
  ["t1", "La barre latérale clignote à la reconnexion", "pluto", "claude", "works", 48, "Running the panel's tests"],
  ["t6", "Glass: the blur read from the host's image", "uwui", "claude", "works", 1312, "Timing four panels at 3840 × 2160"],
  ["t7", "Migrate the queue's file to version 3", "opium", "codex", "waits", 372, "Wants to change src/queue/file.rs"],
  ["t8", "Shadows that crawl when the sun is low", "slime", "claude", "works", 2710, "Comparing 24 images of reference"],
  ["t9", "Read the six change logs of the week", "pluto", "opencode", "works", 130, "Reading Zed's, 4 of 6"],
  ["t10", "Slatty ne retrouve pas les jeux GOG", "slatty", "grok", "failed", 1980, "Stopped: Grok Build exited with code 101"],
  ["t11", "Raccourci pour passer au fil précédent", "pluto", "claude", "unread", 700, "Ctrl+Tab goes to the thread used last. 6 files, tests pass."],
  ["t12", "Why the first frame takes 125 ms", "pluto", "codex", "unread", 3300, "Fonts: 61 ms of the 125. Loaded when first needed, 72 ms remain."],
  ["t13", "Fermer la fenêtre sans arrêter la musique", "opium", "claude", "unread", 5400, "Fait : la fenêtre se ferme, le son continue, l'icône reste."],
  ["t14", "Rows of any height in the virtual list", "uwui", "claude", "rest", 7600, "100,000 rows of mixed heights scroll at 240 Hz."],
  ["t15", "Contraste du bouton principal", "pluto", "claude", "rest", 9100, "De 2,7 à 7,1 contre 1."],
  ["t16", "Une passe de moins pour le bloom", "slime", "codex", "rest", 11000, "0.21 ms saved, same image."],
  ["t17", "Mettre à jour le noyau et garder la veille", "nixos", "claude", "rest", 14000, "La veille marche ; un réglage ajouté pour la carte réseau."],
  ["t18", "Name every control for screen readers", "pluto", "claude", "rest", 16000, "260 controls named, a test refuses the next one without."],
  ["t19", "Un fil perdu après deux coupures", "pluto", "codex", "rest", 19000, "Reproduit, corrigé, trois tests."],
  ["t20", "Covers that load off the interface's thread", "slatty", "claude", "rest", 22000, "No frame above 4 ms with 10,000 covers."],
  ["t21", "Paroles synchronisées", "opium", "claude", "rest", 26000, "Affichées, décalage réglable par chanson."],
  ["t22", "The keyboard's focus ring", "uwui", "codex", "rest", 31000, "Drawn on every control, 3:1 at least."],
  ["t23", "Lire un PDF dans le panneau", "pluto", "claude", "rest", 40000, "PDFium essayé : 9 Mo, 14 ms la page."],
  ["t24", "Collision of the player with thin walls", "slime", "claude", "rest", 52000, "Swept test; 0 of 10,000 throws pass through."],
  ["t25", "Sauvegarder le NAS chaque nuit", "nixos", "claude", "rest", 60000, "Planifié à 3 h, vérifié une fois."],
  ["t26", "Export a chat as Markdown", "pluto", "codex", "rest", 70000, "With its sources and its images."],
  ["t27", "Chargement paresseux des pochettes", "opium", "claude", "rest", 80000, "Mémoire divisée par trois."],
  ["t28", "A menu that never leaves the screen", "uwui", "claude", "rest", 90000, "Flips and slides, 40 cases tested."],
  ["t29", "Ranger les réglages en sept pages", "pluto", "claude", "rest", 100000, "Proposition écrite, rien de codé."],
  ["t30", "Steam Deck: the menus by gamepad", "slatty", "codex", "rest", 120000, "Every screen reached without a pointer."],
  ["t31", "Terrain: seams between tiles", "slime", "claude", "rest", 130000, "Normals shared at the edges."],
  ["t32", "Mesurer la mémoire après sept jours", "pluto", "codex", "rest", 150000, "+4 % en sept jours simulés."],
  ["t33", "Égaliseur à dix bandes", "opium", "claude", "rest", 170000, "Prêt, éteint par défaut."],
  ["t34", "Text that streams, shaped once", "uwui", "claude", "rest", 190000, "Only the last paragraph is shaped again."],
  ["t35", "Notifications muettes pendant un film", "nixos", "claude", "rest", 200000, "Suit l'état plein écran."],
  ["t36", "One search for everything", "pluto", "claude", "rest", 220000, "Design accepted, not started."],
  ["t37", "Réduire la taille du binaire", "pluto", "codex", "rest", 240000, "De 71 à 59 Mo."],
  ["t38", "Water: foam at the shore", "slime", "claude", "rest", 260000, "0.4 ms at 4K."],
  ["t39", "Les listes de lecture partagées", "opium", "grok", "rest", 280000, "Lecture seule, sans compte."],
  ["t40", "Import the library of another launcher", "slatty", "claude", "rest", 300000, "Titles and playtime, nothing else."],
].map(([id, title, project, agent, state, s, line]) => ({ id, title, project, agent, state, at: ago(s), line }));

const WAITS = [
  { id: "w1", thread: "t5", kind: "approval", by: "Subagent “worktree cleaner”", at: ago(95), title: "Delete a folder?", cmd: "rm -rf target/a2-review", why: "The review is merged. This gives back 4.2 GB.", note: "In the worktree a2-review. Files that Git does not track there are lost." },
  { id: "w2", thread: "t2", kind: "approval", by: "Codex", at: ago(260), title: "Push to origin?", cmd: "git push origin a2-timeline", kinds: "git push", why: "The three commits are ready and their tests pass.", note: "Runs 2 hooks, then CI. The branch becomes visible on GitHub." },
  { id: "w3", thread: "t3", kind: "question", by: "Claude Code", at: ago(840), title: "Où placer « É » dans la liste des artistes ?", opts: [["Avec E", "Éluard à côté de Eluard. Ce que font la plupart des lecteurs."], ["Après Z", "L'ordre brut des caractères, celui d'aujourd'hui."], ["Selon la langue du système", "Juste en français et en suédois, mais l'ordre change d'une machine à l'autre."]], more: [{ title: "Et les chiffres ?", opts: [["Avant les lettres", "2Pac avant ABBA. Comme dans tes dossiers."], ["Après les lettres", "ABBA d'abord, 2Pac à la fin."]] }] },
  { id: "w4", thread: "t4", kind: "secret", by: "OpenCode", at: ago(1500), title: "Enter BRAVE_SEARCH_API_KEY", why: "To search the web for agents that cannot.", note: "Kept in your keyring. The agent uses it without seeing it." },
  { id: "w7", thread: "t7", kind: "edit", by: "Codex", at: ago(372), title: "Change the file's format?", path: "src/queue/file.rs", nums: [4, 1], lines: [[" ", 41, "impl QueueFile {"], ["-", 42, "    const VERSION: u32 = 2;"], ["+", 42, "    const VERSION: u32 = 3;"], ["+", 43, "    /// Kept beside the new file until it has been read back once."], ["+", 44, "    const BACKUP: &str = \"queue.v2.bak\";"], ["+", 45, ""], [" ", 46, "    pub fn read(path: &Path) -> Result<Self> {"]], why: "asks before each edit: this project is set to Ask first.", note: "A file of version 2 is migrated, and its copy kept." },
  { id: "w5", thread: null, kind: "limit", by: "Claude", at: ago(610), uses: ["t5", "t1", "t6", "t8"], title: "Claude's 5-hour window is used up at 96 %", why: "At this pace it ends in 20 minutes, before its reset at 14:20. Four threads use it.", opts: [["Pause them until 14:20", "They resume by themselves."], ["Continue with Codex", "Codex has 71 % of its window left."]] },
];

const code = (lang, name, text) => ({ lang, name, text });
const RUNS = [
  ["cargo test -p pluto-core reconnect", "3.1 s", "running 1 test\ntest a_reconnection_never_shows_an_empty_list ... FAILED\n\nassertion `left == right` failed\n  left: 3\n right: 0", 101],
  ["cargo test -p pluto-core reconnect", "2.8 s", "running 1 test\ntest a_reconnection_never_shows_an_empty_list ... ok"],
  ["cargo clippy --all-targets", "11 s", "Finished `dev` profile in 10.94s"],
  ["cargo fmt --check", "0.4 s", "Nothing to change"],
  ["cargo test", "9.8 s", "test result: ok. 214 passed; 0 failed; 0 ignored"],
];
const MAIN = [
  {
    ask: "La barre latérale clignote à chaque reconnexion. Trouve la cause, corrige-la, et ajoute un test qui échoue avant.",
    head: "La liste était vidée puis relue à chaque reconnexion. Elle reste maintenant en place, et seuls les fils qui ont changé bougent.",
    facts: { time: "6 min 12 s", files: 4, add: 86, del: 31, cmds: 5, tests: "214 tests pass" },
    steps: [["search", "Read 14 files", "shell.rs, protocol.rs, sidebar.rs and 11 more"], ["text-search", "Searched rows.clear", "3 places, one of them on reconnect"], ["flask-conical", "Wrote a test", "it failed: 3 empty frames where 0 were expected"], ["pencil", "Edited 4 files", "+86 −31"], ["square-terminal", "Ran 5 commands", "cargo test: 214 passed, 9.8 s", RUNS]],
    body: [
      ["h", "La cause"],
      ["p", "<c>Shell::reconnect</c> appelait <c>rows.clear()</c> avant de redemander l'instantané au serveur. Entre les deux, une à trois images étaient dessinées avec une liste vide<x>shell.rs:212</x>."],
      ["h", "Ce qui change"],
      ["l", ["L'ancienne liste reste affichée jusqu'à l'arrivée de la nouvelle.", "Les deux sont comparées par identifiant : un fil garde sa place, sa sélection et son défilement.", "Un fil supprimé pendant la coupure disparaît une fois, à la fin."]],
      ["code", code("rust", "shell.rs", "let fresh = self.snapshot().await?;\nself.rows.merge_by_id(fresh, |old, new| {\n    old.revision < new.revision\n});")],
      ["t", ["Cas", "Avant", "Après"], [["Coupure de 2 s, 40 fils", "3 images vides", "aucune"], ["Fil supprimé pendant la coupure", "reste jusqu'au clic", "retiré"], ["Fil renommé sur le téléphone", "saute en tête", "garde sa place"]]],
      ["p", "<b>Il reste un cas :</b> le panneau de droite a le même défaut, il perd son défilement. Je ne l'ai pas touché."],
    ],
  },
  { ask: "Oui, fais pareil pour le panneau de droite.", live: true, plan: [["done", "Find where the panel forgets its scroll"], ["done", "Keep it by the item shown, not by pixels"], ["now", "Run the panel's tests"], ["todo", "Measure a reconnection with 40 threads"]], steps: [["search", "Read 6 files", "surfaces.rs, diff_panel.rs and 4 more"], ["pencil", "Edited 2 files", "+34 −9"]] },
];
const DIFF = [
  { path: "crates/pluto-core/src/shell.rs", add: 41, del: 18, open: true, hunks: [["@@ reconnect", [[" ", 208, "    pub async fn reconnect(&mut self) -> Result<()> {"], [" ", 209, "        self.link.open().await?;"], ["-", 210, "        self.rows.clear();"], ["-", 211, "        self.rows.extend(self.snapshot().await?);"], ["+", 210, "        // The old rows stay on screen until the new ones are here."], ["+", 211, "        let fresh = self.snapshot().await?;"], ["+", 212, "        self.rows.merge_by_id(fresh, |old, new| {"], ["+", 213, "            old.revision < new.revision"], ["+", 214, "        });"], [" ", 215, "        self.state = Link::Live;"], [" ", 216, "        Ok(())"], [" ", 217, "    }"]]]] },
  { path: "crates/pluto-core/src/rows.rs", add: 29, del: 4, open: true, hunks: [["@@ impl Rows", [[" ", 61, "impl Rows {"], ["+", 62, "    /// Takes what is newer, keeps the place of what is not, drops what is gone."], ["+", 63, "    pub fn merge_by_id(&mut self, fresh: Vec<Row>, newer: impl Fn(&Row, &Row) -> bool) {"], ["+", 64, "        let mut fresh = by_id(fresh);"], ["+", 65, "        self.0.retain(|row| fresh.contains_key(&row.id));"], [" ", 66, "        for row in &mut self.0 {"]]]] },
  { path: "src/ui/sidebar.rs", add: 6, del: 9, hunks: [["@@ fn sections", [["-", 318, "        if shell.rows.is_empty() { return self.skeleton(ui); }"], ["+", 318, "        if shell.never_loaded() { return self.skeleton(ui); }"]]]] },
  { path: "crates/pluto-core/tests/reconnect.rs", add: 10, del: 0, isNew: true, hunks: [["@@ new file", [["+", 1, "#[tokio::test]"], ["+", 2, "async fn a_reconnection_never_shows_an_empty_list() {"], ["+", 3, "    let mut shell = Shell::with_threads(40).await;"], ["+", 4, "    let frames = shell.cut_for(Duration::from_secs(2)).await;"], ["+", 5, "    assert_eq!(frames.iter().filter(|f| f.rows == 0).count(), 0);"], ["+", 6, "}"]]]] },
  { path: "src/ui/surfaces.rs", add: 22, del: 7, turn: 1, hunks: [["@@ fn show", [["-", 88, "        self.scroll = Scroll::top();"], ["+", 88, "        self.scroll = self.kept.get(&item.id).copied().unwrap_or_default();"]]]] },
  { path: "src/ui/diff_panel.rs", add: 12, del: 2, turn: 1, hunks: [["@@ impl DiffPanel", [[" ", 140, "    fn leave(&mut self, item: &Item) {"], ["+", 141, "        self.kept.insert(item.id, self.scroll);"]]]] },
];
const CHATS = [
  ["c1", "Pourquoi la brume de Pluton est-elle bleue ?", "Today", 900], ["c2", "Lettre de résiliation de l'assurance", "Today", 9000], ["c3", "HDR: paper white explained", "Today", 20000],
  ["c4", "Recette de pain sans pétrissage", "Yesterday", 90000], ["c5", "Compare three e-ink tablets", "Yesterday", 98000, "research"], ["c6", "Plan de révision du permis", "Yesterday", 110000],
  ["c7", "What a mutex costs when nobody waits", "Previous 7 days", 260000], ["c8", "Idées de noms pour une boutique", "Previous 7 days", 300000], ["c9", "Traduire une notice du japonais", "Previous 7 days", 400000], ["c10", "Budget d'un voyage à Lisbonne", "Previous 7 days", 500000],
].map(([id, title, day, s, kind]) => ({ id, title, day, at: ago(s), kind }));
const CHAT = {
  ask: "Pourquoi la brume de Pluton est-elle bleue, alors que ses grains sont rougeâtres ?",
  head: "Parce que les grains sont minuscules : ils renvoient la lumière bleue bien plus que la rouge, quelle que soit leur propre teinte.",
  body: [
    ["p", "La sonde New Horizons a photographié cette brume à contre-jour le 14 juillet 2015. Les grains eux-mêmes sont sans doute gris ou rouges, mais leur façon de disperser la lumière du Soleil donne un halo bleu<s>1</s>."],
    ["h", "D'où viennent les grains"],
    ["p", "Très haut, les ultraviolets cassent l'azote et le méthane. Les morceaux se recombinent en molécules de plus en plus grosses, les tholins, qui tombent en se collant les unes aux autres<s>1</s>. La brume monte à plus de 200 km et se range en une vingtaine de couches<s>2</s><s>3</s>."],
    ["h", "Pourquoi bleu"],
    ["p", "Quand un grain est bien plus petit que la longueur d'onde, la lumière dispersée varie comme 1/λ⁴ : le bleu (450 nm) l'est environ <b>4,4 fois plus</b> que le rouge (650 nm). C'est la même raison que pour notre ciel, avec des grains à la place des molécules d'air."],
    ["p", "Cette brume a un autre effet : elle rayonne sa chaleur vers l'espace, ce qui expliquerait pourquoi l'atmosphère est à environ 70 K au lieu des 100 K attendus<s>4</s>."],
  ],
  sources: [
    ["NASA", "New Horizons Finds Blue Skies and Water Ice on Pluto", "nasa.gov", "8 October 2015", "The grains are likely gray or red: it is their way of scattering light that is blue."],
    ["Science", "The atmosphere of Pluto as observed by New Horizons", "science.org", "18 March 2016", "Gladstone et al. Haze seen to altitudes above 200 km."],
    ["Icarus", "Haze in Pluto's atmosphere", "sciencedirect.com", "July 2017", "Cheng et al. About 20 thin layers."],
    ["Nature", "Haze heats Pluto's atmosphere yet explains its cold temperature", "nature.com", "16 November 2017", "Zhang, Strobel, Imanaka."],
  ],
  used: { calc: "(650 / 450)⁴ = 4.35", memory: "Likes orders of magnitude beside an explanation", past: "HDR: paper white explained", failed: "1 page could not be read: a paywall", kept: "Is reading about Pluto's atmosphere" },
};
const QUOTAS = [["claude", "Claude", 96, "14:20"], ["codex", "Codex", 29, "16:05"], ["grok", "Grok", 12, "tomorrow"]];
const NEXT = [["Update the flake", "tonight, 03:00"], ["Read the week's change logs", "Monday, 08:00"]];
// A thread of several messages, to show the way through it.
const TURNS = { t11: [
  { ask: "Je voudrais un raccourci pour revenir au fil précédent, comme Alt+Tab.", head: "Ctrl+Tab revient au fil utilisé juste avant.", facts: { time: "3 min 20 s", files: 3, add: 58, del: 6, cmds: 3 }, steps: [["search", "Read 7 files", "keys.rs, sidebar.rs and 5 more"], ["pencil", "Edited 3 files", "+58 −6"]],
    body: [["p", "Les fils sont rangés par date de dernière ouverture, pas dans l'ordre de la liste. Un appui passe au précédent ; un second appui ramène au premier."], ["code", code("rust", "keys.rs", "if keys.pressed(Tab) && keys.ctrl() {\n    self.recent.step(keys.shift());\n}")]] },
  { ask: "Et si je garde Ctrl enfoncé ?", head: "Une liste s'ouvre tant que Ctrl est tenu.", facts: { time: "4 min 02 s", files: 2, add: 31, del: 8, cmds: 2 }, steps: [["pencil", "Edited 2 files", "+31 −8"]],
    body: [["p", "Chaque appui sur Tab descend d'une ligne, et le fil s'ouvre quand tu relâches Ctrl. Échap ferme sans rien changer."], ["l", ["Sept fils au plus, le plus récent en haut.", "Un fil supprimé n'y figure plus.", "Un fil d'un autre projet porte son logo."]]] },
  { ask: "Ça marche aussi depuis le champ de texte ?", head: "Oui, et ton brouillon reste dans son fil.", facts: null, steps: [], body: [["p", "Ctrl+Tab n'écrit rien dans un champ, il n'y a donc pas de conflit. Le curseur va dans le champ du fil qui s'ouvre."]] },
  { ask: "Ajoute un test pour le fil supprimé pendant que la liste est ouverte.", head: "Le test est là, et il a trouvé un vrai défaut.", facts: { time: "2 min 41 s", files: 1, add: 23, del: 4, cmds: 4 }, steps: [["flask-conical", "Wrote a test", "it failed: the chosen line pointed to nothing"], ["pencil", "Edited 1 file", "+23 −4"]],
    body: [["p", "Si le fil choisi disparaissait, relâcher Ctrl n'ouvrait rien. La sélection passe maintenant au suivant."], ["t", ["Cas", "Avant", "Après"], [["Le fil choisi est supprimé", "rien ne s'ouvre", "le suivant s'ouvre"], ["Il ne reste qu'un fil", "la liste s'ouvre vide", "rien ne s'ouvre"]]]] },
] };
window.DATA = { TURNS, PROJECTS, AGENTS, T, WAITS, MAIN, DIFF, CHATS, CHAT, QUOTAS, NEXT };
