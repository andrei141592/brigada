"""Private Brigada song lists. Only search terms and playback IDs leave the client."""
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import threading
from contextlib import closing

SONG_DB = Path(os.getenv("XDG_DATA_HOME") or Path.home()/".local/share")/"brigada/music.sqlite3"
SEARCH_PYTHON = Path.home()/".local/lib/brigada/search/bin/python"
SEARCH_SCRIPT = """
import json, sys
from ytmusicapi import YTMusic
songs = YTMusic().search(sys.stdin.read(), filter="songs", limit=20)
print(json.dumps([[s["videoId"], s.get("title",""), ", ".join(
    a["name"] for a in s.get("artists",[]) if a.get("name"))]
    for s in songs[:20] if s.get("videoId")]))
"""


def _label(text):
    return " ".join("".join(c if c.isprintable() else " " for c in str(text)[:300]).split())


def _song(key, title, artist):
    if not re.fullmatch(r"[a-zA-Z0-9_-]{11}", key or ""):
        raise ValueError("Piesă indisponibilă")
    return key, _label(title) or "Fără titlu", _label(artist)


def _caption(song):
    return " — ".join(filter(None, song[1:]))


def search_songs(query):
    if not SEARCH_PYTHON.is_file():
        raise ValueError("Lipsește căutarea · rulează install-search.sh")
    result = subprocess.run([str(SEARCH_PYTHON), "-IB", "-c", SEARCH_SCRIPT],
                            input=query, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, check=True, timeout=15)
    return [_song(*row) for row in json.loads(result.stdout)]


class Songbook:
    """One short transaction per user action. No database access on player ticks."""
    def __init__(self, path=None):
        self.path = path or SONG_DB

    def open(self):
        self.path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
        fd = os.open(self.path, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
        os.close(fd)
        db = sqlite3.connect(self.path, timeout=.5)
        db.execute("PRAGMA foreign_keys=ON")
        db.executescript("""
            CREATE TABLE IF NOT EXISTS lists (
                id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, folded TEXT UNIQUE);
            INSERT OR IGNORE INTO lists(id,name,folded) VALUES(1,'Favorite','favorite');
            CREATE TABLE IF NOT EXISTS songs (
                list_id INTEGER REFERENCES lists(id) ON DELETE CASCADE,
                video TEXT, title TEXT, artist TEXT, position INTEGER,
                PRIMARY KEY(list_id,video));
        """)
        return db

    @staticmethod
    def tracks(db, lid):
        return db.execute("SELECT video,title,artist FROM songs WHERE list_id=? ORDER BY position",
                          (lid,)).fetchall()

    @staticmethod
    def rename(db, lid, name):
        name = _label(name)
        if not name or len(name) > 60:
            raise ValueError("Folosește între 1 și 60 de caractere")
        if lid == 1:
            raise ValueError("Lista Favorite este permanentă")
        try:
            if not lid:
                return db.execute("INSERT INTO lists(name,folded) VALUES(?,?)",
                                  (name, name.casefold())).lastrowid
            db.execute("UPDATE lists SET name=?,folded=? WHERE id=?", (name, name.casefold(), lid))
            return lid
        except sqlite3.IntegrityError:
            raise ValueError("Există deja o listă cu acest nume") from None

    @staticmethod
    def add(db, lid, song):
        db.execute("""INSERT INTO songs SELECT ?,?,?,?,coalesce(max(position),0)+1
                      FROM songs WHERE list_id=? ON CONFLICT(list_id,video) DO NOTHING""",
                   (lid, *song, lid))

    @staticmethod
    def move(db, lid, song, step):
        keys = [r[0] for r in Songbook.tracks(db, lid)]
        i = keys.index(song[0])
        if 0 <= i + step < len(keys):
            keys.insert(i + step, keys.pop(i))
            db.executemany("UPDATE songs SET position=? WHERE list_id=? AND video=?",
                           [(n, lid, key) for n, key in enumerate(keys, 1)])


class MusicMenu:
    def __init__(self, book=None):
        self.book = book or Songbook()
        self.seq = 0
        self.page = {}
        self.options = []
        self.back = None
        self.results = []
        self.query = ""
        self.worker = None
        self.reply = None

    def show(self, title, options=(), back=None, prompt="", index=0):
        self.options = list(options)
        self.back = back
        self.page = dict(seq=self.seq, title=title, labels=[o[0] for o in options],
                         prompt=prompt, index=index, back=bool(back))

    def search(self, text):
        if not text:
            return self.show("Caută", prompt="Melodie sau artist")
        if self.worker and self.worker.is_alive():
            raise ValueError("Căutare în curs")
        self.query = text[:160]
        self.results = []
        self.reply = None
        self.show("Se caută…")
        seq = self.seq

        def run():
            try:
                rows = search_songs(self.query)
                message = "" if rows else "Niciun rezultat"
            except (OSError, ValueError, TypeError, subprocess.SubprocessError) as exc:
                rows = []
                message = str(exc) if type(exc) is ValueError else "Căutare indisponibilă"
            self.reply = seq, rows, message
        self.worker = threading.Thread(target=run, daemon=True)
        self.worker.start()

    def poll(self):
        if self.reply:
            seq, rows, message = self.reply
            self.reply = None
            if seq == self.seq:
                self.results = rows
                self.show_results(message)
        return self.page

    def show_results(self, message=""):
        self.show(message or f"Rezultate · {self.query}",
                  [(_caption(s), "song", 0, s) for s in self.results] +
                  [("Caută din nou", "search")], ("search",))

    def command(self, cmd, current, play):
        self.seq = cmd["seq"]
        op = cmd["value"]
        try:
            if op == "current":
                action = ("song", 0, _song(current.get("id"), current.get("title"), current.get("author")))
            elif op in ("home", "search", "favorites"):
                action = ("list", 1) if op == "favorites" else (op,)
            else:
                if self.page.get("seq") != cmd.get("page"):
                    raise ValueError("Lista s-a schimbat")
                if op == "back":
                    action = self.back
                elif op == "submit" and self.page["prompt"]:
                    action = self.form
                else:
                    action = self.options[int(op)][1:]
            if not action:
                return self.show("")
            kind, *args = action
            text = _label(cmd.get("text", ""))
            if kind == "search":
                self.form = ("search",)
                return self.search(text if op == "submit" else "")
            if kind == "results":
                return self.show_results()
            with closing(self.book.open()) as db, db:
                db.execute("BEGIN IMMEDIATE")
                self.navigate(db, play, kind, *args, text=text)
        except (ValueError, sqlite3.Error, OSError, IndexError, KeyError) as exc:
            message = str(exc) if type(exc) is ValueError else "Bibliotecă indisponibilă"
            self.show(message, [("Listele mele", "home"), ("Caută", "search")])

    def navigate(self, db, play, kind, lid=0, song=None, *, text=""):
        lists = dict(db.execute("SELECT id,name FROM lists ORDER BY id"))
        if lid and lid not in lists:
            raise ValueError("Lista a fost ștearsă")
        if kind in ("home", "pick"):
            rows = db.execute("""SELECT id,name,count(video) FROM lists LEFT JOIN songs
                                 ON lists.id=songs.list_id GROUP BY id ORDER BY id""")
            self.show("Adaugă în" if song else "Listele mele · Brigada",
                      [(f"{'★ ' if i == 1 else ''}{name} · {n}",
                        "add" if song else "list", i, song) for i, name, n in rows] +
                      [("＋ Listă nouă", "new", 0, song)],
                      ("song", lid, song) if song else None)
            return
        if kind in ("new", "rename"):
            self.form = ("name", lid, song)
            return self.show("Redenumește" if lid else "Listă nouă",
                             back=("list", lid) if lid else ("pick", 0, song),
                             prompt="Numele listei")
        if kind == "name":
            lid = self.book.rename(db, lid, text)
            lists[lid] = text
            kind = "add" if song else "list"
        if kind == "delete" and lid != 1:
            return self.show(f"Ștergi lista «{lists[lid]}»?",
                             [("Renunță", "list", lid), ("Șterge lista", "erase", lid)], ("list", lid))
        if kind == "erase" and lid != 1:
            db.execute("DELETE FROM lists WHERE id=?", (lid,))
            return self.navigate(db, play, "home")
        if kind == "song":
            favorite = db.execute("SELECT 1 FROM songs WHERE list_id=1 AND video=?", (song[0],)).fetchone()
            options = [("▶ Redă", "play", lid, song), ("＋ Adaugă în listă", "pick", lid, song)]
            if lid != 1:
                options.append(("☆ Scoate din Favorite", "unfav", lid, song) if favorite else
                               ("★ Adaugă la Favorite", "add", 1, song))
            if lid:
                tracks = self.book.tracks(db, lid)
                if song != tracks[0]:
                    options.append(("↑ Mută mai sus", "up", lid, song))
                if song != tracks[-1]:
                    options.append(("↓ Mută mai jos", "down", lid, song))
                options.append(("Scoate din listă", "remove", lid, song))
            return self.show(_caption(song), options, ("list", lid) if lid else
                             (("results",) if song in self.results else ("home",)))
        if kind == "play":
            tracks = self.book.tracks(db, lid) if lid else [song]
            if not tracks or (song and song not in tracks):
                raise ValueError("Lista s-a schimbat")
            play(tracks, tracks.index(song) if song else 0)
            return self.show("")
        if kind == "unfav":
            db.execute("DELETE FROM songs WHERE list_id=1 AND video=?", (song[0],))
            return self.navigate(db, play, "song", lid, song)
        if kind == "add":
            self.book.add(db, lid, song)
        if kind == "remove":
            db.execute("DELETE FROM songs WHERE list_id=? AND video=?", (lid, song[0]))
        if kind in ("up", "down"):
            self.book.move(db, lid, song, -1 if kind == "up" else 1)
        tracks = self.book.tracks(db, lid)
        options = [("▶ Redă lista", "play", lid)] if tracks else []
        if lid != 1:
            options.extend([("Redenumește", "rename", lid), ("Șterge lista…", "delete", lid)])
        options.append(("Caută melodii", "search"))
        start = len(options)
        options.extend((f"{i}. {_caption(s)}", "song", lid, s) for i, s in enumerate(tracks, 1))
        back = ("results",) if kind == "add" and song in self.results else ("home",)
        self.show(f"{lists[lid]} · {len(tracks)}", options, back,
                  index=start + tracks.index(song) if song in tracks else 0)
