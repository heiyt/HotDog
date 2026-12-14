"""Drive the bundled window's permission callbacks with a stand-in for GTK."""
import runpy
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace as Obj
from unittest.mock import MagicMock, patch

class Request:
    def __init__(self, audio=True, video=False, display=False):
        self.audio,self.video,self.display=audio,video,display
        self.outcome=None
    def allow(self): self.outcome=True
    def deny(self): self.outcome=False

def launch(mode="manual"):
    gtk=MagicMock()
    gtk.ResponseType=Obj(NO=-9,YES=-8,ACCEPT=-3)
    app=gtk.Application.return_value
    app.get_active_window.return_value=None
    web=MagicMock()
    web.UserMediaPermissionRequest=Request
    web.user_media_permission_is_for_audio_device=lambda r:r.audio
    web.user_media_permission_is_for_video_device=lambda r:r.video
    web.user_media_permission_is_for_display_device=lambda r:r.display
    view=web.WebView.return_value
    view.get_uri.return_value=home
    mods={"gi":MagicMock(),"gi.repository":Obj(Gtk=gtk,WebKit=web)}
    with patch.dict(sys.modules,mods),patch.object(sys,"argv",["-",home,mode,str(grant)]):
        try:runpy.run_path(str(Path(__file__).resolve().parents[1]/"ui/phosh.py"))
        except SystemExit:pass
    app.connect.call_args.args[1](app)
    web.WebsitePolicies.assert_called_once_with(autoplay=web.AutoplayPolicy.ALLOW)
    web.WebView.assert_called_once_with(website_policies=web.WebsitePolicies.return_value)
    handlers={c.args[0]:c.args[1] for c in view.connect.call_args_list}
    decision=MagicMock()
    decision.get_navigation_action().get_request().get_uri.return_value="https://example.org/"
    assert handlers["decide-policy"](view,decision,web.PolicyDecisionType.NAVIGATION_ACTION)
    decision.ignore.assert_called_once()
    reset=next(c.args[1] for c in view.get_user_content_manager().connect.call_args_list
               if c.args[0].endswith("::resetHotDogMic"))
    def ask(response=None,**opts):
        req=Request(**opts)
        gtk.MessageDialog.reset_mock()
        handlers['permission-request'](view,req)
        if response is not None:
            dlg=gtk.MessageDialog.return_value
            dlg.connect.call_args.args[1](dlg,response)
        else:
            gtk.MessageDialog.assert_not_called()
        return req.outcome
    return view,ask,reset

home="http://127.0.0.1:17833/"
with tempfile.TemporaryDirectory() as work:
    grant=Path(work)/"mic-allowed"
    view,ask,reset=launch()
    assert ask(-9) is False and not grant.exists()
    assert ask(-8) and ask() and not grant.exists()
    view,ask,reset=launch()
    assert ask(-3) and grant.is_file()
    view,ask,reset=launch()
    assert ask() and not ask(video=True) and not ask(display=True) and not ask(audio=False)
    view.get_uri.return_value='http://127.0.0.1:17834/'
    assert not ask()
    view.get_uri.return_value=home
    reset(None,None)
    view.reload.assert_called_once()
    assert not grant.exists() and not ask(-9)
    view,ask,reset=launch("login")
    assert ask() and not grant.exists() and not ask(video=True)
    view,ask,reset=launch()
    assert ask(-9) is False
    print("PASS: deny, once, remember across windows, revoke, login, URL and media restrictions")
