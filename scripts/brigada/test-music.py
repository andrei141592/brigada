"""Offline catalog and private playback checks, using a disposable database."""
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch, Mock
import music
import player

SONGS = [('aaaaaaaaaaa', 'Piesa A', 'Artist'), ('bbbbbbbbbbb', 'Piesa B', 'Artist')]


class Tests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.book = music.Songbook(Path(tmp.name)/'music.sqlite3')
        self.p = player.Player()
        self.p.music = music.MusicMenu(self.book)
        self.d = self.p.desktop = Mock()
        self.d.state = dict(player=dict(trackState=0, videoProgress=0), video=dict(
            id=SONGS[0][0], title=SONGS[0][1], author=SONGS[0][2], durationSeconds=180))
        self.d.poll.return_value = self.d.state
        self.d.playlists = []
        self.d.status = ""
        self.d.revision = 0
        self.seq = 0
        self.page = {}
        self.p.refresh()

    def do(self, key, text=''):
        self.seq += 1
        if key.startswith('>'):
            key = str(next(i for i, label in enumerate(self.page['labels']) if key[1:] in label))
        self.p.command(dict(action='catalog', seq=self.seq, page=self.seq-1, value=key,
                            text=text, identity=self.p.view['identity']))
        if self.p.music.worker:
            self.p.music.worker.join(timeout=1)
        self.page = self.p.refresh()['catalog']
        return self.page

    def search(self):
        with patch.object(music, 'search_songs', return_value=SONGS) as search:
            self.assertTrue(self.do('search')['prompt'])
            self.assertIn('Piesa A', self.do('submit', 'Artist')['labels'][0])
            search.assert_called_once_with('Artist')

    def test_search_create_add_move_rename_remove_delete(self):
        self.search()
        self.do('>Piesa A')
        self.do('>Adaugă în listă')
        self.do('>Listă nouă')
        self.do('submit', 'Acasă')
        self.assertIn('Acasă · 1', self.page['title'])
        self.search()
        self.do('>Piesa B')
        self.do('>Adaugă în listă')
        self.do('>Acasă')
        self.do('>Piesa B')
        rows = self.do('>mai sus')['labels']
        self.assertIn('1. Piesa B', rows[-2])
        self.assertIn('2. Piesa A', rows[-1])
        self.do('>Redenumește')
        self.do('submit','Nou')
        self.p.music = music.MusicMenu(self.book)
        self.do('home')
        self.do('>Nou')
        self.do('>Piesa A')
        self.do('>Scoate din listă')
        self.assertEqual(self.page['title'], 'Nou · 1')
        self.do('>Șterge lista')
        self.do('>Renunță')
        self.assertEqual(self.page['title'], 'Nou · 1')
        self.do('>Șterge lista')
        self.do('>Șterge lista')
        self.assertNotIn('Nou',str(self.page['labels']))
        self.assertEqual(self.book.path.stat().st_mode & 0o777, 0o600)
        self.d.send.assert_not_called()

    def test_favorites_stay_private_and_unique(self):
        self.do('current')
        self.do('>Adaugă la Favorite')
        self.do('current')
        self.do('>Adaugă în listă')
        self.do('>Favorite')
        self.assertEqual(self.page['title'], 'Favorite · 1')
        self.do('current')
        self.do('>Scoate din Favorite')
        self.assertEqual(self.do('favorites')['title'], 'Favorite · 0')
        self.do('home')
        self.do('>Listă nouă')
        self.assertIn('deja',self.do('submit','FaVoRiTe')['title'])
        self.d.send.assert_not_called()

    def test_search_failure_and_stale_menu(self):
        with patch.object(music,'search_songs',side_effect=OSError()):
            self.do('search')
            self.assertIn('indisponibilă', self.do('submit','Artist')['title'])
        self.do('home')
        self.seq -= 1
        self.assertIn('schimbat',self.do('0')['title'])
        self.d.send.assert_not_called()

    def test_play_selection_sends_only_one_id_and_respects_pause(self):
        self.do('current')
        self.do('>Adaugă la Favorite')
        self.search()
        self.do('>Piesa B')
        self.do('>Adaugă la Favorite')
        self.do('>Redă lista')
        self.d.send.assert_called_once_with('changeVideo', dict(videoId=SONGS[0][0]))
        self.d.state['player'].update(trackState=1, videoProgress=179)
        self.p.refresh()
        self.p.command(dict(action='toggle', identity=self.p.view['identity']))
        self.d.state['player']['trackState'] = 0
        self.p.refresh()
        self.d.send.assert_called_with('pause')
        self.p.command(dict(action='next', identity=self.p.view['identity']))
        self.d.send.assert_called_with('changeVideo', dict(videoId=SONGS[1][0]))

    def test_transition_at_end(self):
        self.p.play_selection(SONGS, 0)
        self.d.state['player'].update(trackState=1,videoProgress=179)
        self.p.refresh()
        self.d.state['video']['id'] = 'ccccccccccc'
        self.p.refresh()
        self.d.send.assert_called_with('changeVideo', dict(videoId=SONGS[1][0]))
        self.assertEqual(self.d.send.call_count,2)


if __name__ == '__main__':
    unittest.main()
