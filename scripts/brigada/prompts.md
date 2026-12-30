# Arhiva locală de prompturi

Opțional pe Linux, cu Python 3.11+, SQLite și systemd pentru utilizator.
La fiecare secundă, serviciul verifică procesele interactive Codex și Claude
Code din panourile sesiunii locale Brigada și citește incremental fișierele
JSONL ale agenților. Nu înregistrează tastatura. Reține textul promptului
trimis, ora UTC, agentul, sesiunea și directorul. Un mesaj numai cu imagine
poate avea text gol. Fișierele atașate nu sunt copiate.

Baza este locală, 0600, în clar, fără expirare sau sincronizare. Inclusiv
secretele trimise în prompturi rămân acolo. Nu o adăuga în Git.
Proiectul este primul director sub ~/Projects sau directorul de lucru
complet în afara lui. Pentru altă rădăcină setează BRIGADA_PROJECTS_DIR
în mediul serviciului. Locația bazei respectă XDG_DATA_HOME.

## Activare inițială din rădăcina clonei

Folosește același mediu HOME și XDG_DATA_HOME ca serviciul. Instalarea
de mai jos se oprește dacă găsește fișiere existente.

```sh
(
set -eu
p="$HOME/.local/lib/brigada/prompts.py"
u="$HOME/.config/systemd/user/brigada-prompts.service"
for file in "$p" "$u" "${p%/*}/prompt-words.py"; do test ! -e "$file"; test ! -L "$file"; done
python3 -ISB scripts/brigada/test-prompts.py
install -Dm600 scripts/brigada/prompt-words.py "${p%/*}/prompt-words.py"
install -Dm600 scripts/brigada/prompts.py "$p"
install -Dm644 scripts/brigada/brigada-prompts.service "$u"
python3 -ISB "$p" init
systemctl --user daemon-reload
systemctl --user enable --now brigada-prompts.service
)
```

Implicit, init stabilește ora curentă și refuză o bază existentă.
Pentru o oră explicită folosește init --since cu data ISO 8601 și fus orar.
Verificare fără afișarea prompturilor și numărare pe proiecte cu CLI-ul sqlite3 opțional

```sh
systemctl --user is-active brigada-prompts.service
python3 -ISB ~/.local/lib/brigada/prompts.py status
sqlite3 -readonly "${XDG_DATA_HOME:-$HOME/.local/share}/brigada/prompts.sqlite3" \
  'SELECT project, agent, count(*) FROM prompts GROUP BY project, agent;'
```

Oprire cu păstrarea bazei prin `systemctl --user disable --now brigada-prompts.service`.
Reactivare cu `systemctl --user enable --now brigada-prompts.service`.
La repornire sunt recitite sesiunile încă deschise, inclusiv mesaje din
pauză, cu deduplicare după agent, sesiune și eveniment. Sesiunile închise
între două verificări pot lipsi. Este necesar ca agentul să scrie istoricul
local într-un format recunoscut. Pentru o copie consistentă folosește
comanda .backup din sqlite3 într-un director privat, cu umask 077.


## Compararea estimărilor cu timpul scurs

Tabelul `multiplier_history` păstrează ora UTC, multiplicatorul și ritmul
în cuvinte pe minut. `observed` indică prima citire după schimbare,
`config_mtime` ora fișierului anterior, iar `config_change` schimbarea
înregistrată direct. Schimbările între două citiri pot lipsi. La actualizare,
instalează și prompt-words.py lângă prompts.py înainte de repornirea
serviciului de arhivare.

Pentru aceeași comparație ca în panou folosește un singur multiplicator
pentru toate proiectele. Alege intervalul după sent_at, numără cuvintele cu
WORD din prompt-words.py și rotunjește numai la final. Pentru întregul
istoric, începutul este settings.since. Timpul scurs include pauzele.
