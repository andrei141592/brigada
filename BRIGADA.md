# Brigada v0.2.0 pentru Linux

**30 decembrie 2026 · distribuție din surse** · [Instalare și recuperare](scripts/brigada/README.md) · [Ghid pentru agenți](.agents/skills/brigada/SKILL.md)

Brigada este o distribuție independentă bazată pe Herdr. Versiunea Brigada
este identificată prin tagul `brigada-v0.2.0`. Binarul păstrează numărul
Herdr 0.9.5 pentru compatibilitate. Comenzile de actualizare Herdr folosesc
distribuția originală.

## Noutăți față de [25 decembrie](https://github.com/andrei141592/brigada/compare/90efcb8e...brigada-v0.2.0)

- Alege Codex, Claude Code sau un terminal după alegerea proiectului.
  F2 taie linia în terminalele cu scurtături standard.
- Lista Agents arată iconița proiectului și numărul de comprimări.
  Clicurile păstrează ordinea agenților în modul grouped.
- AI Quota include și fereastra Claude de cinci ore. Cu arhiva activată,
  comută între Tokens și ~Time pe proiecte și pe zile.
- [Arhivarea prompturilor](scripts/brigada/prompts.md) este opțională și
  dezactivată implicit. Activarea separată păstrează textul integral local,
  în clar, fără termen de ștergere. Include datele sensibile din mesaje.
  Estimarea ~Time se bazează pe toate cuvintele trimise, inclusiv textul
  lipit. Factorul implicit este 3 la un ritm de 150 de cuvinte pe minut.
  [Poți regla factorul fără recompilare](scripts/brigada/README.md#ai-quota-și-superv).

## Inventarul modificărilor față de Herdr

Față de [baza din 5 decembrie](https://github.com/andrei141592/brigada/commit/fc0f99a5c54e40e60270c4f91c20ebaef03bb924),
[inventarul](scripts/brigada/diferente.csv) cuprinde 40 de fișiere
modificate și 58 noi. Detaliile de mai jos includ și funcțiile introduse
în decembrie înainte de v0.2.0.

## Pornire pentru agenți

Urmează [skill-ul Brigada](.agents/skills/brigada/SKILL.md) și
[instalarea Linux](scripts/brigada/README.md). Din rădăcina clonei,
`scripts/brigada/manage.py doctor --build` verifică uneltele obligatorii
și raportează separat integrările opționale. Pentru o instalare nouă,
`scripts/brigada/manage.py install` compilează, instalează selectorul și
validează configurația. Se oprește dacă găsește fișiere existente.

`brigada doctor` verifică instalarea în JSON. Comenzile `brigada config`
oferă `defaults`, `show`, `export`, `apply` și `restore` pentru configurația
TOML și pentru posturile radio cu `--player`. Calea surselor se memorează
la instalare. Directoarele proiectelor și VoxCLI se pot configura separat.

## Organizarea agenților

- **Creare și selectare.** În bara extinsă, `+` de lângă Agents deschide un
  tab în spațiul curent. Alegi proiectul, apoi Codex, Claude Code sau Terminal.
  Un clic pe rând focalizează agentul. Controlul de sortare rămâne separat.
- **Nume mai clare.** Poți afișa direct numele tabului, inclusiv când este
  singurul din spațiu. Dacă două sesiuni se numesc `demo`, apar ca `demo1`
  și `demo2`, în ordinea afișată. Când rămâne una, revine la `demo`.
  Numele reale ale taburilor rămân intacte.
- **Iconițe de proiect.** După cercul de stare apare același simbol pentru
  toți agenții unui proiect local. Poți alege simbolurile în
  [project-icons.json](scripts/brigada/README.md#lista-agents).
- **Reordonare și parcare.** În `grouped`, clicul păstrează ordinea agenților
  activi. După 10 minute fără prompt trimis sau răspuns, un agent trece
  sub linie dacă nu lucrează. Îl poți consulta fără să-l reactivezi.
  Un mesaj nou sau o nouă execuție îl readuce la finalul grupei active. Poți și să tragi agentul pe rândul dorit.
  Sub linia punctată îl parchezi, iar deasupra îl readuci. Pe linie schimbă
  grupa. Poți parca toți agenții. Cei noi intră în grupa activă. Dacă dai
  drumul în afara listei, mutarea se anulează.
- **Ce se păstrează.** Agenții parcați rulează în continuare și trimit
  notificări. Taburile și spațiile rămân pe loc. Navigarea urmează ordinea
  afișată, inclusiv în lista cu mai multe conexiuni. Trecerea prin `priority`
  păstrează ordinea manuală. Reconectarea o resetează. Fișierul opțional
  `agent-order.json` permite restaurarea manuală pentru agenții locali.
- **Închidere.** Bifa ✓ apare când apropii cursorul de capătul rândului.
  Apăsarea și eliberarea trebuie să aibă loc pe aceeași bifă, fără tragere.
  Închiderea respectă `confirm_close` și este disponibilă pe conexiunea
  activă, cu stare actualizată.
- **Întrerupere.** Stop apare lângă promptul unui agent local Codex sau
  Claude Code care lucrează, dacă există loc. Trimite Escape o singură dată
  în panoul focalizat. Conversația rămâne deschisă.

## Context, comprimări și întrebări

| Indicator | Ce înseamnă |
|---|---|
| Procent după nume | Context ocupat în sesiunea locală Codex sau Claude Code (cu integrarea statusLine), inclusiv la agenții parcați. O conversație nouă începe la 0%. |
| Nume roșu | Conversația Codex sau Claude Code a trecut prin cel puțin o comprimare. Marcajul dispare la o conversație nouă. |
| `×2` lângă agent | Două comprimări ale conversației locale Codex sau Claude Code. La zero, contorul este ascuns. |
| Număr de comprimări în subsol | Totalul pentru conversația Codex curentă, dacă bara include `context-used` și există loc. |
| Bulină roșie sau × | Agent blocat, inclusiv o întrebare Codex care așteaptă răspuns. Turcoaz indică `Done`. |

Clientul urmărește la două secunde evenimentele locale și citește incremental
înregistrările complete. Calculul pentru Codex 0.180.0 scade rezerva de
12.000 de tokeni din consum și capacitate. După comprimare, procentul poate
lipsi până la următoarea măsurătoare. Asocierea ambiguă, Claude Code și
conexiunile la distanță nu primesc un procent estimat.

Când recunoaște invitația de a răspunde în panoul Codex focalizat, Brigada
deschide întrebarea o singură dată prin Shift+←. Utilizatorul alege răspunsul.
Întrebările din fundal sunt semnalate și în Agents.

## Consum, cote și dictare

În sesiunea locală, **AI Quota** ocupă zona de deasupra agenților.
Modul Navigate readuce lista de spații. Zona pornește la 58% din bara
laterală și se poate redimensiona trăgând separatorul.

- **Istoric pe zile.** Fiecare furnizor cu date are propriul total și până
  la șapte zile calendaristice, cu azi prima. Codex și Claude pot afișa
  simultan câte șapte zile. Conturile aceluiași furnizor împart istoricul.
  Barele se raportează la maximul propriu. La înălțime mică au prioritate
  zilele recente, iar totalul acoperă în continuare toată perioada.
- **Projects.** Selectezi Today sau 7d și derulezi lista cu rotița. Vezi
  milioane de tokeni și ponderea fiecărui proiect în consumul local cumulat al Codex și Claude Code.
  Outside grupează activitatea din afara directorului de proiecte. Sursele
  și orele de citire diferă de cele ale istoricului Omarchy Agents.
- **Ritmul de consum.** Pace weekly compară cota folosită cu timpul scurs.
  FREE RESET indică un credit care expiră înaintea resetării săptămânale.
  Today goal și Still need estimează ținta și restul până la termen.
  Culorile țin cont de ritmul necesar și de ultimele patru ore. Last 3d avg
  folosește cele trei zile complete anterioare. Semnul `~` indică o estimare
  sau date parțiale. Activarea creditului rămâne manuală.
- **Actualizare.** Clientul Linux urmărește modificările prin inotify,
  recitește datele la un minut și oferă Refresh. După 35 de minute fără
  date noi apare Stale data, iar estimările de ritm sunt ascunse.
- **VoxCLI · Mic.** Indicatorul urmărește la cinci secunde sursa selectată
  pentru dictare, inclusiv trecerea la sursa de rezervă. Nu deschide
  microfonul și nu indică dacă se înregistrează.

## Conversații noi și reluare

`brigada fresh` verifică sursa și `PROJECT_STATE.md` fără să deschidă un tab.
La cererea explicită de înlocuire, `--replace` pregătește Codex implicit sau
Claude Code cu `--agent claude`, în același proiect și spațiu. Sursa poate
fi oricare dintre cei doi agenți.

1. Brigada verifică identitatea conversației, panoul și terminalul. Așteaptă
   un prompt liber în noul tab și context 0% pentru Codex. Configurarea
   Claude Code și aprobările rămân în mâna utilizatorului.
2. După încheierea răspunsului vechi, reverifică ambele panouri. Distinge
   sugestiile estompate de textul scris. O ciornă în sursă oprește închiderea.
   Într-un tab Codex nou, textul scris după prima validare se păstrează și
   nu mai blochează inutil finalizarea.
3. Mută focusul numai dacă sursa încă îl deține. Închide exclusiv sursa
   validată și păstrează istoricul pe disc. La refuz, sursa rămâne deschisă,
   iar fișierul de stare `.fresh` consemnează motivul. Pentru o destinație
   Codex deja creată, `--reuse PANE TERMINAL` cere în continuare prompt gol
   și context 0%, evitând încă un tab.

La reluarea unui agent salvat, serverul setează `HERDR_SKIP_PICKER=1` doar
pentru `brigada-project-shell`. Astfel selectorul de proiecte nu mai consumă
comanda de reluare ca text de căutare. Corecția intră în vigoare la următoarea
pornire a serverului actualizat.

## Editare și imagini în Foot

- F2 trimite Ctrl+E și Ctrl+U în orice panou de terminal. În Codex, Claude
  Code și Bash taie linia curentă. Ctrl+Y reinseră textul tăiat. Numai în
  Codex, Ctrl+Z trimite F7 pentru anulare. F2 înlocuiește funcția proprie
  a aplicației, inclusiv afișarea avertismentelor în Codex.
- Lansarea Codex cu `TERM_PROGRAM=brigada` evită spațiul rezervat unei
  miniaturi Kitty invizibile în Foot. Pentru procesele vechi, clientul
  restrânge vizual rândurile goale și aliniază cursorul și clicurile cu
  promptul. Bara de stare și indicațiile împart un rând. Modul de copiere
  păstrează ecranul original. Ctrl+V atașează imaginea originală.
- **Super+V** folosește o regulă Hyprland externă pentru clasa
  `org.omarchy.brigada` și utilitarul local de lipire. Depozitul include
  testul de regresie. Instalarea regulii și a utilitarului se face separat.

## Mini-player

Cu mouse-ul activ, bara audio poate înlocui bara de taburi și se adaptează
la ferestre înguste. Poți schimba sursa, piesa, poziția și volumul din
tastatură sau cu mouse-ul. Plierea permite continuarea redării. Atașarea
clientului lasă redarea oprită dacă nu era deja pornită.

| Sursă | Funcții și dependențe |
|---|---|
| Local | Fișiere, directoare și liste M3U/M3U8 prin mpv privat, cu volum separat de mixerul sistemului. |
| Radio | Trei poziții configurabile prin adrese HTTPS autorizate, temporar sau în `player.json`. |
| YouTube Music Desktop | Asociere prin Companion pe socket Unix, controlul redării, playlisturi și coadă. Aplicația rulează separat de browser. |
| Căutare și bibliotecă | Căutare opțională prin ytmusicapi. Listele și favoritele proprii păstrează metadate în SQLite local, fără sincronizare cu contul. |

Clientul verifică pauza la schimbarea sursei pentru a evita redarea simultană.
Dacă este instalat, pluginul extern Winamp preia controlul audio în locul
adaptorului inclus. Fișierul `player.disabled` permite revenirea la bara clasică.

## Instalare și întreținere

- Lansatorul separă sesiunea `brigada`, configurația și binarul instalat de
  Herdr. Numele Brigada apare în ecranul inițial, meniuri, setări, diagnostic,
  mesaje Git worktree și oprirea Linux. Pachetul Cargo rămâne `herdr` 0.9.5.
  Dependența existentă `time` are și opțiunea `parsing`.
- `brigada reload-ui --status` identifică primul client în JSON. `--build`
  compilează și instalează, `--install` acceptă un binar deja construit,
  iar comanda simplă reatașează interfața. Lansatorul verifică sesiunea,
  configurația și compatibilitatea. Dacă noul client iese în primele 0,8 s,
  încearcă revenirea la binarul anterior. Serverul și terminalele continuă
  să ruleze. Meniurile și selecțiile temporare se pot pierde.
- Lansatorul cere `--confirm-stop` pentru oprirea serverului sau sesiunii,
  transferul serverului live și actualizare. Regulile din [AGENTS.md](AGENTS.md)
  cer acord explicit pentru operațiile care afectează sesiunea live.
- **Integrări opționale.** Configurația personală, selectorul avansat Nexus,
  regulile desktop, Omarchy Agents, VoxCLI, Winamp și aplicațiile audio au
  instalări separate. Depozitul include un selector simplu, adaptoare și
  scripturi de instalare pentru căutare și YouTube Music Desktop.
  `BRIGADA_PROJECTS_DIR` permite raportarea pe proiecte fără plugin extern.

## Compilare și verificări

`scripts/brigada/dev.py` folosește rețetele Herdr, un director de compilare
comun și un blocaj local pentru a evita două compilări simultane prin script.
Implicit folosește patru lucrări Cargo, două teste simultane, prioritate
CPU redusă și compilare incrementală pentru build și benchmark. Rezultatele
testelor nu sunt reutilizate pentru a omite verificări.

| Comandă | Ce verifică |
|---|---|
| `scripts/brigada/dev.py status` | Configurația efectivă, fără compilare |
| `scripts/brigada/dev.py ui-check` | Testele clientului, arhitectura, scalarea randării, compilarea și sesiunea izolată |
| `scripts/brigada/dev.py check` | Fluxul complet `just check` cerut înainte de commit |
| `git diff --check fc0f99a5` | Probleme de spațiere în diferențele fișierelor urmărite |

Pe Linux, `scripts/brigada/test-install.sh --build` verifică instalarea și
pornirea într-un HOME temporar. `python3 -B scripts/brigada/test-manage.py`
verifică restaurarea configurației, permisiunile și refuzul conflictelor.
`scripts/brigada/test-restore.sh` folosește un agent simulat. Vezi și
[procedura pentru o instalare Herdr existentă](scripts/brigada/README.md#compilare-și-verificări-pe-nexus).
