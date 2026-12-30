# Brigada pe Linux

[Ce s-a schimbat](../../BRIGADA.md) · [Skill pentru agenți](../../.agents/skills/brigada/SKILL.md) · [Arhivă SQLite pentru prompturi](prompts.md)

## Instalare dintr-o clonă curată

Din rădăcina proiectului, cu un cont obișnuit, folosește Linux cu suport
pentru pidfd, Bash și Python 3.11+ la `/usr/bin/python3`. Pentru compilare
ai nevoie de Git, compilator C, Rust prin rustup (vezi `rust-toolchain.toml`)
și mise. Scriptul de compilare cere prin mise Zig 0.16.0 și just 1.60.0.
La prima rulare pot fi necesare accesul la rețea și descărcarea uneltelor.

```sh
scripts/brigada/manage.py doctor --build
scripts/brigada/manage.py install
export PATH="$HOME/.local/bin:$PATH"
brigada doctor
brigada config check
```

Dacă ai deja un binar de încredere compilat din acest fork, folosește
`scripts/brigada/manage.py install --binary target/release/herdr` în locul
compilării. Instalarea creează lansatorul și selectorul în `~/.local/bin`,
programul și adaptoarele în `~/.local/lib/brigada` și configurația în
`~/.config/brigada/config.toml`. Orice destinație ocupată oprește instalarea.
Nu sunt modificate profilul shell, instalarea Herdr sau sesiunile existente.
Acest instalator servește instalărilor noi. Pentru actualizarea binarului
vezi secțiunea despre reîncărcare.

Comenzile de administrare noi scriu JSON pe stdout și ies cu 0 la succes.
`doctor --build` verifică uneltele locale de bază. `brigada doctor` verifică
instalarea și validarea TOML. Consultă `required`, `missing`, `optional`,
`command` și `on_path`. Un instrument detectat poate necesita autentificare.
Verificările nu descarcă nimic și nu pornesc sesiuni.

Pornește `brigada` într-un terminal. Selectorul inclus acceptă un nume
relativ la directorul de proiecte, o cale absolută, `~/…`, `./…` sau Enter
pentru Bash în directorul curent. După alegerea unui director, folosește
1 sau Enter pentru Codex, 2 pentru Claude Code, 3 pentru terminal sau 0
pentru revenire. Agentul ales trebuie să fie instalat și autorizat. Pentru lansare directă într-un panou
nou, selectorul recunoaște `BRIGADA_START_AGENT=codex` sau `claude`.
Nu exporta această variabilă global.

## Configurare reversibilă

`brigada config defaults` întoarce șablonul TOML generat pentru instalări
noi. Acesta activează mouse-ul și confirmarea închiderii, afișează tabul
și agentul și dezactivează onboarding și căutarea actualizărilor Herdr.
Celelalte câmpuri folosesc valorile implicite Herdr. `config show` arată
calea, secțiunile și opțiunile de interfață principale. Pentru toate
câmpurile, inclusiv eventualele date private, exportă într-un fișier nou.

Exemplu reproductibil pentru o instalare nouă într-un mediu de test, cu jq.
Comenzile modifică temporar opțiunea mouse-ului și restaurează fișierul.

```sh
set -eu
work=$(mktemp -d)
brigada config show
brigada config export "$work/original.toml"
sed 's/^mouse_capture = true$/mouse_capture = false/' "$work/original.toml" > "$work/edit.toml"
brigada config apply "$work/edit.toml" > "$work/result.json"
brigada config check
brigada config show | jq -e '.ui.mouse_capture == false'
brigada config restore "$work/original.toml"
brigada config export "$work/after.toml"
cmp "$work/original.toml" "$work/after.toml"
```

`apply` și `restore` folosesc un fișier complet. Verifică sintaxa și rulează
`config check` pe copie înainte de înlocuirea atomică. Dacă datele sunt
identice, `changed` este fals. La înlocuire, `backup` indică fișierul anterior.
Exporturile și copiile au permisiuni 0600. Păstrează-le private și în afara Git.
Pentru configurația radio adaugă `--player` după acțiune. De exemplu,
`brigada config export --player posturi.json`. La prima creare exportă
înainte valorile implicite. Restaurarea lor lasă pe disc lista goală.
`show --player` afișează doar numele posturilor. Aplică schimbările TOML prin
Reload Config sau la următoarea pornire. Playerul recitește lista la atașare.

| Variabilă | Implicit | Utilizare |
|---|---|---|
| `BRIGADA_CONFIG_PATH` | `~/.config/brigada/config.toml` | Cale absolută alternativă, păstrată în mediu și după instalare |
| `BRIGADA_SOURCE` | Clona reținută în `source.json` | Directorul sursă pentru `reload-ui --build` după mutarea clonei |
| `BRIGADA_PROJECTS_DIR` | `~/Projects` în selector | Setează explicit o cale absolută pentru a activa și raportul pe proiecte fără pluginul Omarchy |
| `BRIGADA_VOXCLI_DIR` | `~/Projects/voxcli` | Director de încredere din care se importă `mic_route.py` |

Variabilele se setează înainte de pornire. Omarchy Agents, VoxCLI, Winamp,
mpv și YouTube Music Desktop sunt opționale. Integrarea Super+V depinde de
desktop. Selectorul inclus funcționează independent de configurația Nexus.
Secțiunile următoare includ și instrucțiuni specifice instalării Nexus.

## Verificare izolată

Din rădăcina proiectului, după compilare, rulează cu Python 3 și tmux

```sh
python3 -B scripts/brigada/test-manage.py
scripts/brigada/test-install.sh
scripts/brigada/test-restore.sh
```

`test-install.sh --build` verifică și fluxul de compilare. Folosește un HOME
temporar, un server tmux separat și cache-urile de compilare existente.
`test-manage.py` verifică inclusiv conflictele, fișierele invalide,
permisiunile și restaurarea. Testele nu necesită conturi de agenți.

## Actualizarea interfeței

Prima fereastră deschisă cu `brigada` primește comenzile de reîncărcare.
Alte ferestre se pot conecta separat. Lansatorul folosește un socket Unix
abstract Linux per utilizator și sesiune, separat de protocolul Herdr.

- `brigada reload-ui --status` afișează PID-ul clientului principal în JSON.
- `brigada reload-ui --build` compilează în clona selectată prin mise și
  just, apoi instalează binarul pentru următoarea conectare.
- `brigada reload-ui --install target/release/herdr` folosește un binar local
  deja compilat. Folosește doar executabile de încredere.
- `brigada reload-ui` reconectează clientul cu binarul deja instalat.

La schimbarea binarului, lansatorul verifică întâi configurația, sesiunea
și compatibilitatea cu serverul. Închide doar propriul proces client și
reconectează interfața în același terminal. Dacă noul client iese în primele
0,8 secunde, restaurează binarul anterior și încearcă reconectarea. Verifică
apoi interfața și `brigada pane list`. Se pot pierde selecții și meniuri
temporare. Procesele din panouri rulează pe server. Modificările de server
intră în vigoare numai la o repornire separată, aprobată explicit de utilizator.

Lansatorul cere opțiunea explicită `--confirm-stop` înaintea comenzilor
`server stop`, `session stop`, `server live-handoff` și `update`. Aceasta este
o protecție împotriva greșelilor în lansator. Nu filtrează accesul direct
la API sau la executabil. Agenții trebuie să respecte și regula din AGENTS.md.

## Compilare și verificări pe Nexus

`scripts/brigada/dev.py` rulează rețetele originale din justfile, pe rând,
cu prioritate CPU redusă (nice +10), în același director `target`.
Un blocaj local prin flock împiedică două invocări ale acestui script să
compileze simultan. Comenzile Cargo sau just lansate separat nu folosesc
blocajul. Cargo decide ce fișiere poate reutiliza. Rezultatele testelor nu
se memorează pentru a sări peste verificări. Scriptul elimină din mediul
proceselor copil configurația și identificatorii sesiunii Herdr active.
Când o comandă așteaptă blocajul, timpul de așteptare se adaugă la durata
afișată de Cargo. `status` afișează setările efective fără compilare.

```sh
scripts/brigada/dev.py status
scripts/brigada/dev.py test-one client::shell::quota
scripts/brigada/dev.py ui-check
scripts/brigada/dev.py check
python3 -B scripts/brigada/test-dev.py
```

`ui-check` rulează în ordine `just test-one client::shell`,
`just ui-hot-path-architecture-test`, `just bench-render-scale`, `just build`,
`test-manage.py`, `test-install.sh` și `scripts/brigada/test-live.sh`. Prima eroare oprește secvența. Se aplică
în continuare verificările specifice modificării, `just check` înainte de
commit și toate cerințele Herdr pentru distribuție. Testele izolate folosesc
același binar pe care îl verifică ulterior `brigada reload-ui --build`.
Comanda de reîncărcare face doar pasul de compilare și reconectare, după
testare. Nu pornește și nu înlocuiește serverul.

| Variabilă | Implicit | Efect local |
|---|---|---|
| `BRIGADA_BUILD_JOBS` | 4 | Lucrări Cargo simultane, 1–64 |
| `BRIGADA_TEST_THREADS` | 2 | Teste nextest simultane, 1–64 |
| `BRIGADA_INCREMENTAL` | 1 | Cache incremental pentru build și bench-render-scale, 0 îl dezactivează |

Prima compilare și primul benchmark pregătesc cache-uri distincte. Versiunile
optimizate păstrează profilul release. Compilarea incrementală poate schimba
împărțirea codului între unitățile de compilare, deci compară performanța
cu aceleași setări. Pentru măsurători cu profilul standard rulează
`BRIGADA_INCREMENTAL=0 scripts/brigada/dev.py bench-render-scale`.
Pentru o singură compilare standard rulează
`BRIGADA_INCREMENTAL=0 scripts/brigada/dev.py build`. Variabilele prefixate
la comandă nu modifică setările următoarei rulări. Nu șterge `target`
între modificări. Pentru lansări folosește fluxul Herdr original.

Pentru aspect, verifică întâi `~/.config/brigada/config.toml`. Culorile
din `[theme.custom]`, `sidebar_width` și `tab_bar_position` din `[ui]`
și `rows` din `[ui.sidebar.agents]` se pot modifica fără recompilare.
Testează copia cu `BRIGADA_CONFIG_PATH=/cale/copie.toml brigada config check`.
Păstrează configurația originală pentru revenire. După aplicare verifică
`brigada config check` și folosește Reload Config din meniu. Structura
internă a secțiunilor personalizate precum AI Quota rămâne în Rust.

Pe Linux x86_64, dacă testul de redescoperire găsește `/usr/bin/herdr`
în locul binarului de probă, poți izola numai acest test cu bubblewrap.
Comanda de mai jos păstrează toate testele și aserțiunile. Celelalte teste
SSH au nevoie de mediul lor obișnuit. Fișierul de sistem rămâne intact.
Etapa Windows cere în continuare SDK-ul.

```sh
(
  set -eu
  work=$(mktemp -d)
  trap 'rm "$work/mask" "$work/runner" && rmdir "$work"' EXIT
  touch "$work/mask"
  cat > "$work/runner" <<'RUNNER'
#!/bin/sh
set -eu
for arg do
    if [ "$arg" = machine_api_recovers_a_stale_path_before_sending_a_mutation ]; then
        exec bwrap --dev-bind / / --ro-bind "${0%/*}/mask" /usr/bin/herdr -- "$@"
    fi
done
exec "$@"
RUNNER
  chmod 700 "$work/runner"
  env -i HOME="$HOME" USER="$USER" PATH="$HOME/.cargo/bin:/usr/bin:/bin" \
    LANG=C.UTF-8 TERM=xterm-256color \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="$work/runner" \
    scripts/brigada/dev.py check
)
```

## Reluarea după repornire

Doar pentru reluarea nativă a unei sesiuni salvate cu shell-ul
`brigada-project-shell`, serverul transmite `HERDR_SKIP_PICKER=1` procesului
pornit în directorul salvat. Astfel Bash primește comanda de reluare.
Panourile obișnuite păstrează selectorul. Nu exporta variabila global.
După compilare, rulează `scripts/brigada/test-restore.sh` din rădăcină.
Testul folosește un HOME temporar, selectorul inclus, tmux și un Codex simulat. BRIGADA_TEST_PICKER poate selecta un alt script de încredere.

## Întreținere

Fișierele `launcher` (0755) și `ui.py` (0644) se instalează în
`~/.local/lib/brigada/`, lângă binarul `brigada`. `~/.local/bin/brigada`
este linkul spre lansator. După schimbarea lansatorului se detașează doar
clientul cu Ctrl+Space, apoi D, și se rulează din nou `brigada`.

Cu binarul release construit, rulează `scripts/brigada/test-live.sh`
din rădăcina proiectului. Testul creează un HOME și directoare XDG temporare,
un terminal tmux izolat și o sesiune proprie. Verifică reîncărcarea din
exterior și dintr-un panou, protecția la oprire și continuitatea proceselor.

## AI Quota și Super+V

În sesiunea locală `brigada`, bara extinsă arată AI Quota deasupra listei
Agents. În modul Navigate reapare temporar lista de spații. Pe Linux, clientul
urmărește prin inotify directorul `$XDG_STATE_HOME/omarchy/agents/usage/`
(implicit `~/.local/state/omarchy/agents/usage/`). Grupează schimbările pe
150 ms și recitește rezumatele la fiecare minut pentru cronometru și ca
rezervă. Brigada nu scrie în fișierele de consum sau istoricul pluginului.

Pe Nexus, Omarchy Agents actualizează datele la 5 minute. Verifică prin
`omarchy bar get omarchy.agents refreshIntervalSec`. Pentru setare rulează
`omarchy bar set omarchy.agents refreshIntervalSec 300 --json`.
Valoarea implicită anterioară este 900. Clic pe Refresh trimite
`omarchy-shell omarchy.agents refresh`. „sent” confirmă trimiterea, „failed”
indică o eroare. Butonul se reactivează după 5 secunde.

Claude afișează separat consumul și resetarea sesiunii de 5 ore când Omarchy Agents furnizează o fereastră activă.

Pace weekly arată consumul minus ținta liniară săptămânală, în puncte
procentuale. Dacă primul credit de resetare expiră înaintea resetării
săptămânale, FREE RESET arată timpul rămas pentru folosirea lui manuală.
Today goal estimează totalul de tokeni pentru azi. Still need estimează
câți mai sunt de consumat până la miezul nopții locale sau expirarea
creditului, dacă aceasta e mai devreme. Ambele valori sunt dinamice.
Cota rămasă se împarte proporțional cu timpul rămas până la expirare.
Conversia folosește tokenii locali din fereastra săptămânală curentă
împărțiți la fracția consumată. Prima zi parțială se estimează proporțional
cu durata. Totalul zilei include tokenii deja consumați azi.
Semnul ~ marchează o estimare. Modelele, cache-ul și consumul pe alte
dispozitive pot schimba raportul dintre tokeni și cotă. Fără o bază de
calcul (zile lipsă, consum zero sau conturi separate), Today left arată
punctele procentuale rămase pentru azi.

Cu [arhiva de prompturi](prompts.md) activă înainte de atașare, în loc de
Projects apar butoanele Tokens și ~Time. Pe bare înguste Tokens devine Tok.
~Time afișează durata estimată de rostire înmulțită implicit cu 3 pentru
toate prompturile Codex și Claude Code, inclusiv textul tastat și lipit.
Formula în minute este `cuvinte × multiplicator / 150`. Baza de 150 de
cuvinte pe minut este un
[reper de vorbire](https://students.unimelb.edu.au/academic-support/academic-skills/communication-skills-study-assessment/oral-assessments/speaking-clearly)
fără calibrare individuală. Sub un minut apare <1m, apoi minute rotunjite
și ore (de exemplu 1h05m), inclusiv peste 24h. Ponderile și barele folosesc
numărul de cuvinte înainte de rotunjire. Pentru 150 de cuvinte apar 3m.

Pentru reglaj fără compilare, editează
`${XDG_CONFIG_HOME:-~/.config}/brigada/prompt-time.json`. Exemplu
`{"multiplier":3}`. Valori întregi de la 1 la 100, unde 1 arată durata
simplă de rostire. Un fișier absent sau invalid revine la 3. Modificările
se aplică la clic pe ~Time sau în cel mult 15 s în condiții normale.
Verifică valoarea efectivă cu
`python3 -ISB scripts/brigada/prompt-words.py | jq .multiplier`.
Baza SQLite rămâne neschimbată.

Today și 7d aleg intervalul listei de proiecte. Graficul arată
totalul pe zile locale, de la începutul arhivei, pentru cel mult șapte zile.
Prima zi poate fi incompletă. Numerele contează, semnele de punctuație
izolate nu contează, iar formele cu cratimă sau apostrof interior sunt un
singur cuvânt. Se include și textul lipit sau codul trimis în prompt.
Cotele de sus rămân independente. Tokens revine la consumul de tokeni.
Modul implicit la reatașare este Tokens. Cititorul SQLite deschide baza doar
pentru citire la 15 s, la selectarea ~Time și la Refresh. Clientul primește
doar agregate. Verifică prin `python3 -ISB scripts/brigada/test-prompt-words.py`
și `scripts/brigada/test-live.sh` după compilare.

Sub Projects, fiecare serviciu cu istoric are un total și consumul zilnic
din ultimele șapte zile calendaristice, cu ziua curentă prima. Barele sunt
raportate la maximul serviciului respectiv. Conturile aceluiași serviciu
împart un singur istoric. Dacă lipsesc rânduri pe ecran, serviciile împart
spațiul și afișează mai întâi zilele recente. Totalul rămâne pentru întreaga
perioadă indicată. Test local cu două servicii în `scripts/brigada/test-live.sh`.

Last 3d avg arată media zilnică de tokeni din cele trei zile calendaristice
complete anterioare zilei de azi, în ora locală. O zi cu zero tokeni intră
în medie. Dacă lipsește vreo zi, rândul nu apare. Culoarea Today goal compară
ritmul necesar până la expirarea creditului cu cel până la resetarea
săptămânală, înainte de rotunjire. Verde pentru un surplus sub 20%,
portocaliu între 20% și 50% inclusiv și roșu peste 50%.
Brigada nu activează credite. După 35 de minute fără date noi, apare
Stale data și ritmurile sunt ascunse.

Still need compară tokenii rămași cu proiecția la rata medie din ultimele
patru ore, inclusiv pauzele. Verde dacă ritmul ajunge până la termenul
țintei de azi, portocaliu dacă trebuie crescut cu cel mult 20%, roșu dacă
e nevoie de mai mult sau consumul recent este zero. Dacă lipsesc date
anterioare ferestrei de patru ore sau raportul este incomplet, culoarea
rămâne neutră. O țintă deja atinsă apare verde.

Projects adună consumul local Codex și Claude Code după directorul de lucru.
Scriptul inclus în binar, adaptat din andrei.quota/projects.py, citește
sesiunile Codex și fișierele JSONL din `$CLAUDE_CONFIG_DIR/projects`
(implicit `~/.claude/projects`), inclusiv sesiunile subagenților.
Pentru Claude adună tokenii de intrare, ieșire, scriere și citire din cache
o singură dată pe răspuns. Ritmul Still need pentru Codex folosește exclusiv
consumul Codex din ultimele patru ore. Test cu `python3 -ISB scripts/brigada/test-usage.py`.
Clic pe Today (implicit) sau 7d pentru ultimele șapte zile calendaristice,
inclusiv azi. Când lista depășește spațiul,
numărul din paranteze arată totalul proiectelor. Pe bare înguste poate
apărea doar +. Rotița peste listă derulează proiectele. Fiecare rând arată
milioane de tokeni și ponderea din totalul perioadei. Outside grupează
activitatea din afara ~/Projects. Semnul ~ indică date parțiale. Selecția
se păstrează până la reconectarea clientului. Raportul se recitește la
60 s și la Refresh, separat de Omarchy Agents. Comanda de verificare este

```sh
python3 -IS scripts/brigada/codex-usage.py
python3 -IS scripts/brigada/test-usage.py
```

Scanarea pornește dacă există projects.py al pluginului, dacă este definit
BRIGADA_PROJECTS_DIR sau dacă există baza locală de prompturi. Pentru Today
se însumează doar rândurile cu age egal cu 0. Totalurile pot diferi de
Omarchy Agents deoarece folosesc surse și momente de citire diferite.

Pentru un singur abonament, Tokens arată totalul și consumul local pe zile
din ultimele șapte zile calendaristice, azi inclusiv. Barele sunt relative
la maximul zilnic. Sursa este recentDays din Omarchy Agents, agregată pe
furnizor. Zilele lipsă sunt omise. Tokenii nu intră în calculul Pace.

În Brigada, secțiunea superioară ocupă implicit 58% din bara laterală.
Tragerea separatorului deasupra Agents salvează proporția aleasă manual.
La 34 de rânduri sau mai mult, secțiunea lasă spațiu și înainte de FREE
RESET și după microfon. Un rând liber separă mereu istoricul de microfon.

Sub AI Quota, „VoxCLI · Mic” arată sursa selectată pentru dictare pe Linux.
La fiecare 5 secunde, clientul consultă funcția resolve din
`~/Projects/voxcli/mic_route.py` cu preferințele VoxCLI. Pentru intrarea
implicită folosește wpctl. Indicatorul nu arată dacă se înregistrează.
Nu deschide microfonul. Dacă modulul lipsește la pornire sau secțiunea are
mai puțin de 13 rânduri, indicatorul este ascuns. Verifică sursa locală cu
`python3 -ISB scripts/brigada/vox-mic.py`. Testul `scripts/brigada/test-live.sh`
simulează comutarea la microfonul de rezervă.

Pe Nexus, Super+V din Foot folosește `~/.local/bin/herdr-universal-paste`.
În `~/.config/hypr/bindings.lua`, ramura pentru Foot trebuie să includă și
clasa `org.omarchy.brigada`. Test local fără acces la clipboard sau tastatură
prin `lua scripts/brigada/test-super-v.lua`.
Filtrul de procese trebuie să includă `ps -C herdr,brigada`. Pentru imagini
în clientul din prim-plan, Hyprland trimite Ctrl+V. Textul păstrează
comanda obișnuită de lipire.

## Codex în Foot pe Nexus

Selectorul local `~/.local/bin/brigada-project-shell` folosește ca rcfile
`~/.local/lib/brigada/codex.bash`, instalat din `scripts/brigada/codex.bash`.
Acesta setează `TERM_PROGRAM=brigada` doar la lansarea Codex. În 0.180.0,
valoarea `herdr` declanșează o probă Kitty la care terminalul virtual răspunde
pozitiv chiar dacă Foot nu poate afișa imaginea. Miniatura invizibilă ocupa
patru rânduri. Ctrl+V atașează în continuare imaginea originală. Modificarea
se aplică proceselor lansate din selector după instalare. Pentru revenire,
restabilește calea `lib/herdr-projects/codex.bash` în selectorul Brigada.

Pentru procesele Codex deja deschise, clientul Brigada restrânge vizual
cele patru rânduri goale rezervate miniaturii deasupra promptului cu
`[Image #…]`. Bara de stare, scurtăturile și avertismentele împart ultimul
rând. În panouri înguste, scurtăturile apar doar dacă încap. Clientul
repoziționează cursorul împreună cu textul și păstrează rândurile introduse
în mesaj. Aceste ajustări sunt locale panoului Codex focalizat și depind de
`context-used`. În modul de copiere se păstrează ecranul original.
Testul izolat `scripts/brigada/test-codex.sh cursor` compară rândul
cursorului cu rândul promptului gol înainte, în timpul și după întreruperea
unui răspuns Codex simulat local.

În panoul local Codex focalizat, clientul recunoaște rezumatul de întrebări
cu număr și indicația stilizată `shift+← to answer` sau `⇧← to answer`.
Trimite o singură dată Shift+←. Codex gestionează săgețile, Enter și
revenirea la mesaj cu Shift+→. Nu se trimite niciun răspuns automat.
Întrebările în așteptare folosesc indicatorul Herdr pentru `Blocked`
(bulină roșie sau ×), chiar dacă agentul lucrează. Turcoazul indică `Done`.
În tabul activ clientul recunoaște rezumatul și comenzile întrebării deschise.
Pentru celelalte taburi urmărește evenimentele din fișierul conversației la
două secunde. După răspuns revine culoarea stării curente.

În Agents, lângă numele tabului, procentul indică spațiul ocupat în
contextul sesiunii locale Codex sau Claude Code, inclusiv pentru agenții parcați.
Pentru Codex, clientul citește ultimul eveniment complet `token_count` cu date de utilizare.
Pentru Codex 0.180.0 scade 12.000 de tokeni din totalul ultimului răspuns
și din capacitatea ferestrei, apoi rotunjește procentul la întreg.
O sesiune Codex nouă pornește la 0%. După comprimare, procentul reapare
la următoarea măsurătoare. Conexiunile la distanță nu furnizează această măsurătoare aici.

Pentru Claude Code, instalatorul include `claude-context.py`. Activează-l
în `~/.claude/settings.json` după salvarea unei copii. Dacă există deja o
comandă `statusLine.command`, pune înaintea ei
`python3 -ISB "$HOME/.local/lib/brigada/claude-context.py" | `.
Dacă nu există, exemplul de mai jos păstrează bara Claude fără text suplimentar.

```json
{"statusLine":{"type":"command","command":"python3 -ISB \"$HOME/.local/lib/brigada/claude-context.py\" >/dev/null"}}
```

Filtrul transmite datele nemodificate comenzii existente. În Brigada scrie
doar procentul `context_window.used_percentage` raportat de Claude, în
`~/.cache/brigada/claude-context/<session_id>`. Clientul ignoră valori
anterioare pornirii sesiunii. Pentru revenire restaurează comanda inițială.
Test cu Claude Code și furnizor local prin `scripts/brigada/test-codex.sh stop-claude`.

În lista Agents, după prima comprimare, numele tabului devine roșu.
Lângă numele agentului apare numărul de comprimări din conversație,
de exemplu `codex ×2`. La zero nu apare niciun contor. Dacă lipsește
rândul agentului, contorul apare după procentul de pe tab, când încape.
Dacă rândurile nu includ un tab, se colorează numele agentului. Bulina
păstrează starea curentă. Marcajul urmărește conversația locală Codex
sau Claude Code și dispare la o conversație nouă, inclusiv în același
proiect. Pentru Claude Code se verifică PID-ul, momentul pornirii și
ID-ul sesiunii interactive, apoi evenimentele `system/compact_boundary`.

Pe Linux, `codex-context.py` inclus în client verifică la două secunde
fișierele rollout deschise de procese Codex aferente socketului și panoului.
Numără doar înregistrările complete de tip `compacted`, incremental.
Când fișierul CLI lipsește sau asocierea e ambiguă, nu afișează o estimare.
Afișarea contorului în subsol necesită `context-used` în `tui.status_line` și suficient spațiu.
Dacă e nevoie, scurtează capătul din dreapta al barei.

După `just build`, rulează `scripts/brigada/test-codex.sh` cu Codex 0.180.0,
Python 3.14, tmux, Sway, ImageMagick și wl-clipboard. Folosește un compositor
izolat și răspunsuri HTTP simulate local. Verifică imaginea primită, alegerea
celei de-a doua opțiuni și rezultatul `/compact`. Rulează și
`scripts/brigada/test-codex.sh legacy` pentru vechiul mediu de pornire și
verificarea barei pe un singur rând. Pentru fișiere incomplete,
schimbări de conversație și ambiguități, rulează
`python3 -ISB scripts/brigada/test-context.py`.

## Ștergerea liniei în Brigada

În modul terminal, F2 fără modificatori trimite Ctrl+E și Ctrl+U în panoul
focalizat, indiferent de agent. În Codex, Claude Code și Bash cu tastele
standard, cursorul ajunge la sfârșitul liniei și textul liniei este tăiat.
F2 nu trimite Enter sau Ctrl+C. Ctrl+Y reinseră textul tăiat. În Codex,
Ctrl+Z trimite F7 pentru Undo și nu suspendă procesul. F5 trece la aplicație.

Ferestrele de dialog Brigada și scurtăturile configurate explicit au
prioritate. Aplicațiile nu mai primesc F2 pentru funcțiile lor proprii,
inclusiv lista de avertismente Codex. În alte editoare și meniuri efectul
depinde de comenzile asociate cu Ctrl+E și Ctrl+U.

Teste izolate cu `scripts/brigada/dev.py test-one brigada_f2`,
`scripts/brigada/test-codex.sh cut-line` și
`scripts/brigada/test-codex.sh cut-line-claude`.

Pe Nexus, Hyprland folosește F6 pentru muzică și F8 pentru VoxCLI. Înainte de schimbarea
unei taste verifică și scurtăturile sistemului cu `hyprctl binds -j` și
`omarchy menu keybindings --print`, apoi Foot, Brigada și Codex. Testul
în tmux ocolește scurtăturile desktopului.

## Lista Agents

În `~/.config/brigada/config.toml`, configurația locală afișează proiectul
din tab fără prefixul spațiului, inclusiv pentru un singur tab.

```toml
[ui.sidebar.agents]
rows = [["state_icon", "machine", "tab"], ["agent"]]
```

Dacă primul element este `state_icon`, Brigada afișează după el o iconiță
pentru proiectele locale din `BRIGADA_PROJECTS_DIR` (implicit `~/Projects`).
Subdirectoarele și sesiunile redenumite păstrează iconița proiectului.
Directorul `Archived` este exclus. Pe rânduri foarte înguste, procentul
de context are prioritate.

Poți alege câte un caracter de o coloană pentru fiecare director în
`${XDG_CONFIG_HOME:-~/.config}/brigada/project-icons.json`. De exemplu,

```json
{"player": "♫", "demo": "★"}
```

Pentru celelalte proiecte, simbolul se alege automat după numele directorului.
Elimină o intrare pentru a reveni la simbolul automat. Reîncarcă interfața
cu `brigada reload-ui` după modificări.

Bifa apare în ultimele cinci coloane ale rândului, la cel mult o linie de
centrul bifei. Cât timp e ascunsă nu primește clicuri. Pe butonul de trei
coloane se afișează „Închide” și fundalul roșu. Un clic stânga pe ✓
închide panoul agentului conform setării `confirm_close`. Pe Nexus aceasta
este dezactivată. Închiderea cere apăsare și eliberare pe aceeași bifă
fără tragere. Un clic în restul rândului focalizează agentul.

În `grouped`, doar un prompt trimis sau un mesaj returnat de agent
resetează cele 10 minute. Clicul, focusul, tastarea, lipirea unei ciorne
și derularea nu mută agentul și nu prelungesc intervalul. Înregistrările
interne de raționament și rezultatele uneltelor nu contează ca mesaje.
Pe Linux, cititorul local verifică incremental conversațiile Codex și Claude
Code la două secunde. Pentru cronometru transmite doar ora ultimului mesaj.
La reatașare se folosește aceeași oră. Fără o măsurătoare se acordă inițial
10 minute. Clientul verifică grupa o dată pe secundă.

Agenții care lucrează rămân deasupra liniei. Starea de lucru nu resetează
cronometrul. La expirare, un agent care nu lucrează trece sub linie.
Un mesaj nou sau începerea unei execuții îl readuce la sfârșitul grupei
active. Ordinea celorlalți agenți rămâne stabilă.

Pentru o mutare manuală, trage agentul cu butonul stâng până pe rândul dorit.
Rândul evidențiat indică poziția finală. Pentru parcare, trage sub linia
punctată. Pentru revenire, trage deasupra ei. Pe linie, agentul schimbă
grupa, inclusiv când toți sunt parcați. Parcarea schimbă doar poziția
în listă. Sesiunile și notificările continuă normal. Agenții noi intră
deasupra liniei. Eliberarea în afara listei anulează
mutarea. Parcarea manuală are prioritate până la următorul mesaj
sau la începutul unei noi execuții. Modul `priority` păstrează regulile lui
de sortare. Ordinea manuală se resetează la reatașare. Taburile și spațiile rămân pe loc.
Pentru restaurarea manuală la reatașare, clientul citește opțional
`agent-order.json` din directorul sesiunii Brigada, lângă `herdr.sock`.
Formatul este `{"active":["w1:p1"],"parked":["w1:p2"]}`, cu ID-uri locale
din `brigada pane list`. Fișierul nu se actualizează automat. Elimină-l după
restaurare pentru a evita reutilizarea ordinii la următoarea conectare.
Verificare izolată prin `scripts/brigada/test-live.sh`.

## Oprirea unei execuții

În Brigada, Stop apare în dreapta promptului Codex sau Claude Code când
agentul local focalizat lucrează, cu mouse activ și terminalul la zi.
Clicul trimite Escape o singură dată acelui panou. Dacă textul ajunge la
margine, butonul folosește spațiul liber de deasupra. Fără loc sau fără
un prompt vizibil în ultimele 12 linii, butonul rămâne ascuns.
Testele `scripts/brigada/test-codex.sh stop` și
`scripts/brigada/test-codex.sh stop-claude` folosesc un furnizor local
și verifică un răspuns nou în același terminal după întrerupere.


## Conversație nouă pe același proiect

În Codex sau Claude Code din Brigada, cere prin text sau dictare „Închide sesiunea asta și
deschide alta pe același proiect”. Instrucțiunea din `~/Projects/AGENTS.md`
îi cere agentului să actualizeze `PROJECT_STATE.md` și să ruleze
la sfârșitul turei comanda pentru agentul cerut.

- „Deschide alta cu Claude” folosește `brigada fresh --replace --agent claude`.
- „Deschide alta cu Codex” folosește `brigada fresh --replace --agent codex`.
- Fără alegere explicită, `brigada fresh --replace` păstrează Codex.

Fără `--replace`, comanda verifică sursa și fișierul de stare și afișează
agentul ales fără să deschidă un tab. Sursa poate fi Codex sau Claude Code.

Lansatorul compară ID-ul conversației raportat de integrare cu
`CODEX_THREAD_ID` sau `CLAUDE_CODE_SESSION_ID`, după agentul din panou, și
creează un tab în același spațiu, cu directorul inițial și selectorul omis.
Așteaptă maximum 30 s pentru detectarea agentului în terminalul nou.
Dacă Claude Code a pornit fără prompt liber, Brigada afișează tabul nou
doar dacă sursa încă are focusul. Ai apoi 3 minute pentru configurare,
autentificare sau confirmarea directorului. Brigada nu trimite răspunsuri.
Lasă promptul gol până la închiderea sursei. La anulare sau expirare,
sursa rămâne deschisă. Pentru Codex verifică și contextul 0%.
După răspunsul agentului, procesul auxiliar revalidează
ambele panouri. Așteaptă două citiri consecutive ale promptului gol și
reverifică destinația după mutarea focusului. Dacă promptul sau procentul
Codex nu este vizibil, repetă verificarea de cel mult 60 de ori, la 250 ms.
Reverifică sursa între încercări. În sursa Codex verifică și stilul
estompat al textului implicit, pentru a proteja ciornele. Pentru un tab
Codex creat de comandă, primul prompt trebuie să fie gol. Textul netrimis
apărut ulterior în destinație rămâne acolo și permite finalizarea.
La `--reuse`, promptul trebuie să rămână gol. Procentul se citește numai
din subsolul de după prompt. Contextul peste 0%, activitatea nouă sau
schimbarea identității opresc transferul. Mută focusul doar dacă sursa
încă îl are și închide doar panoul
sursă. Păstrează istoricul conversației pe disc. La Claude Code, sugestia
estompată din prompt nu contează ca ciornă, textul scris da. Dacă sursa rămâne ocupată 90 s,
există o ciornă sau verificarea eșuează, sursa rămâne deschisă. Tabul nou
poate rămâne deschis pentru verificare. Rezultatul pasului final se află în
`$XDG_STATE_HOME/brigada/<terminal_id>.fresh`, implicit în `~/.local/state`.
La refuz, `retained` include motivul verificării eșuate.

Doar pentru selectorul personalizat vechi de pe Nexus, instalează `fresh.py`, `launcher`, `codex.bash` și `claude.bash` în
`~/.local/lib/brigada/`. Selectorul `~/.local/bin/brigada-project-shell`
folosește `project-shell.patch` (`patch -p1` din directorul selectorului).
Pentru alegerea interactivă aplică apoi `project-agent.patch` tot cu
`patch -p1` pe selectorul Python cu fzf. Verifică mai întâi cu `--dry-run`.
Enter pe proiect deschide lista Codex, Claude Code și Terminal. Folosește
săgețile și Enter sau Esc pentru revenire. Home deschide direct terminalul.
Modificarea se aplică taburilor noi. Pentru revenire folosește `patch -R -p1`
cu același fișier. Testează cu `scripts/brigada/test-picker.sh` pentru
selectorul portabil și `scripts/brigada/test-picker.sh ~/.local/bin/brigada-project-shell`
pentru cel cu fzf. Testele folosesc tmux și agenți simulați.
Textul de sincronizat în instrucțiunile comune este în
`fresh-instructions.md`. Verifică prin `scripts/brigada/test-codex.sh fresh`
și `scripts/brigada/test-codex.sh claude` cu selectorul local instalat. Scenariul `fresh` verifică păstrarea unei ciorne în destinație. Testul creează două taburi izolate, respinge
o identitate greșită și verifică terminalul păstrat și focusul nou.
Scenariul `scripts/brigada/test-codex.sh from-claude` înlocuiește o sursă
Claude Code cu Codex și verifică detectarea ciornei.
Scenariul `scripts/brigada/test-codex.sh claude-setup` pornește și verifică
prima configurare Claude într-un HOME temporar, fără contul personal.

Dacă lansarea a creat deja tabul și transferul s-a întrerupt, verifică
identitatea panoului și terminalului din acel tab. La cererea explicită
de finalizare folosește din sursă `brigada fresh --replace --reuse PANE TERMINAL`.
Opțiunea `--reuse` acceptă doar Codex cu context 0%. Verifică destinația existentă și nu mai creează alt tab. Testează cu
`python3 -B scripts/brigada/test-fresh.py` și `scripts/brigada/test-codex.sh reuse`.

## Mini-player pe Nexus

Pe Nexus, dacă există `~/.local/lib/brigada/player-plugin.py`, clientul folosește pluginul Winamp prin JSON pe linii. Vezi ../omarchy-winamp/README.md din proiectul vecin. Meniurile sunt independente. În acest mod, mpv se închide la 10 s după plecarea ultimului client, iar setările radio temporare se păstrează până atunci. Comportamentul de mai jos la deconectare se aplică adaptorului integrat, folosit în lipsa pluginului.


Clientul Brigada cu mouse activ înlocuiește bara de taburi cu un rând audio.
Sub pragul mobil folosește rândul al doilea din antet. Panoul Agents și
scurtăturile obișnuite de navigare rămân disponibile. Clic pe ♫ alege
sursa, clic pe titlul selectat mută focusul, iar butoanele de transport
se pot folosi și direct cu mouse-ul. Clic pe − pliază fără pauză. Clic pe
+ extinde. Oprirea clientului închide instanța mpv privată, YTM Desktop rămâne
independent. La atașare nu pornește muzică.

Cu focus pe bară, Space comută pauza, x oprește redarea, ←/→ schimbă piesa ori postul, ↑/↓
reglează volumul aplicației, [ și ] derulează 10 secunde unde sunt disponibile,
S alege sursa, − pliază și Esc revine la terminal. În listă folosește
săgețile și Enter sau clic. În editorul de cale folosește text, lipire,
Backspace, Enter sau Esc. Plierea și clicul în terminal restituie focusul.

- YouTube Music Desktop 2.1.0 rulează separat de Chrome. Pe Nexus, pentru o
  instalare nouă, rulează `scripts/brigada/install-ytmd.sh` (Linux x86_64,
  Node 22.12+, npm, ar, bsdtar, curl, desktop-file-validate și GNOME Keyring).
  Scriptul verifică SHA-256 al pachetului publicat de ytmdesktop, refuză
  suprascrierea și instalează în ~/.local. Copia locală folosește Companion
  v1 prin HTTP pe socket Unix în locul portului TCP 9863. Anunțurile mDNS
  și CORS sunt dezactivate. Nu activa Allow browser communication.
  Lansatorul este `~/.local/bin/youtube-music-desktop-app`. La închiderea
  ferestrei aplicația rămâne în tray. Quit o oprește.
  După o cădere, socketurile rămase blochează pornirea cu EADDRINUSE.
  Lansatorul le șterge numai dacă aparțin utilizatorului și refuză
  conexiunea. Test izolat: `python3 scripts/brigada/test-ytmd-launcher.py`.
  Instalările noi pornesc pe pagina principală. Pentru un profil existent,
  în Settings → Playback dezactivează „Continue where you left off” și
  repornește aplicația prin Quit. În versiunea 2.1.0, restaurarea în
  pauză cere o interacțiune în fereastra YTM pentru prima redare.
  Pentru revenire, reactivează opțiunea și repornește aplicația.
- Prima asociere se face după autentificarea în aplicație. În Settings →
  Integrations activează Companion server și Enable companion authorization.
  În Brigada apasă Conectează Brigada. Compară numărul din bară cu cel din
  dialog și aprobă doar dacă numele și numărul coincid. Autorizația se
  păstrează în `~/.config/brigada/ytmd.token` cu permisiuni 0600. Revocarea
  se face în Authorized companions. Nu afișa conținutul fișierului.
  Verificare fără date de cont prin
  `curl --unix-socket "$XDG_RUNTIME_DIR/ytmdesktop-ipc.http" http://localhost/metadata`.
- **Caută** (`/` cu focus pe player) caută după titlu sau artist. Enter
  trimite interogarea la YouTube Music fără cont, prin biblioteca neoficială
  ytmusicapi. Instalare separată cu `scripts/brigada/install-search.sh`
  (uv, Python 3, ytmusicapi 1.12.5). Se cer doar metadate, cel mult 20 de
  rezultate. Interfața de căutare a furnizorului se poate schimba.
  Clic sau săgeți și Enter pe piesă, apoi alege Redă, Adaugă în listă
  sau Adaugă la Favorite. Butonul `+` deschide opțiunile piesei curente.
- **Listele mele** (`l`) și **★** (`f`) sunt locale. Alege Listă nouă
  pentru creare, o listă pentru redenumire sau ștergere cu confirmare,
  o piesă pentru mutare sau eliminare. Roata mouse-ului și ↑/↓ schimbă
  selecția. ← revine, Esc închide. În ferestre înguste intră prin
  ♫ → YouTube Music. Favoritelor locale nu le corespund aprecieri în cont.
  Baza SQLite `$XDG_DATA_HOME/brigada/music.sqlite3`, implicit
  `~/.local/share/brigada/music.sqlite3` (0600), păstrează numele listelor,
  identificatorii, titlurile, artiștii și ordinea. Copiază baza cu playerul
  închis pentru backup. Nu se salvează audio. Listele nu se sincronizează.
  Redarea trimite doar identificatorul piesei către YTM Desktop, deci
  redările se pot vedea în istoricul contului. Redă lista folosește
  ordinea de la pornire. Anterior și Următor parcurg acea selecție.
- Clic pe Playlisturi YTM sau Coadă, apoi pe piesă ori playlist. Cu focus,
  tastele p și q deschid aceleași liste. În ferestre înguste folosește
  ♫ → YouTube Music. Playlisturile se cer la nevoie și rămân în memorie
  60 s. Coada afișează maximum 1.000 de intrări. Dacă YTM afișează o piesă la 0:00 cu starea necunoscută,
  Play pornește direct piesa deja selectată. Dacă selecția lipsește,
  cere încărcarea după ID cu playlistul disponibil și trimite Play o
  singură dată când coada confirmă piesa și redarea încă nu a început.
  Stop sau schimbarea piesei anulează comanda în așteptare.
  După pauză, Play reia de la poziția curentă. Dacă în 8 secunde YTM
  nu confirmă redarea sau încărcarea, bara afișează un mesaj.
  Stop pune pauză și revine la început dacă durata este disponibilă.
  Pentru Local și Radio, Stop închide doar mpv privat și păstrează selecția.
- Radio are pozițiile LoFi, Meditative și Synthwave. La prima alegere
  introdu adresa HTTPS a unei transmisii neprotejate pe care ai dreptul
  să o redai. Adresele introduse se păstrează în memorie până la
  deconectare. Nu sunt incluse fluxuri de muzică protejată. La alegerea
  postului apasă Play. LIVE nu are durată. Anterior/următor parcurg
  posturile configurate.
- Local acceptă o cale absolută sau cu ~ către un fișier, director sau
  playlist M3U/M3U8 local autorizat. Maximum 5.000 de fișiere, fără
  recursie. Playlisturi UTF-8 de maximum 1 MiB, fără URL-uri. Selectarea
  pregătește lista. Play pornește redarea. Volumul software inițial este
  50%. Comenzile nu afectează mixerul sistemului.
- Schimbarea sursei așteaptă confirmarea pauzei dacă YTM Desktop redă.
  Redarea activă în YTM Desktop blochează pornirea mpv. Brigada nu
  controlează alte aplicații sau filele Chrome.

Configurare opțională în `~/.config/brigada/player.json` (sau sub
`XDG_CONFIG_HOME`). Implicit `{"stations":{}}`. Cheile permise în
`stations` sunt `LoFi`, `Meditative`, `Synthwave`. Valorile sunt adrese
HTTPS. Nu stoca secrete în adrese. Folosește `jq '.stations | keys'` pe
fișier pentru a inspecta doar numele. La reatașare se recitește fișierul.
Pentru bara clasică, creează `~/.config/brigada/player.disabled` cu touch.
Pentru reactivare, redenumește acel fișier. După schimbare folosește
`brigada reload-ui`. Verifică mai întâi `brigada reload-ui --status`.

Implementarea se află în `src/client/shell/player/` și
`src/platform/linux/player.rs`. Adaptoarele incluse `scripts/brigada/player.py`
și `scripts/brigada/ytmd.py` folosesc Python 3 și socketuri Unix private.
Biblioteca locală și căutarea sunt în `scripts/brigada/music.py`.
Teste fără rețea cu `python3 -B scripts/brigada/test-music.py`.
Verificare izolată prin `python3 -B scripts/brigada/test-player.py` și
după `just build` prin `scripts/brigada/test-player.sh`.
