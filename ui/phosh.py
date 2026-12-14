"""Hotdog's local window on the Phosh desktop. Rust owns the loopback server."""
import gi
import sys
from pathlib import Path
gi.require_version("Gtk", "4.0")
gi.require_version("WebKit", "6.0")
from gi.repository import Gtk, WebKit

home = sys.argv[1]
login = sys.argv[2] == "login"
grant = Path(sys.argv[3])
app = Gtk.Application(application_id="local.hotdog.VoiceWindow")


def activate(application):
    existing = application.get_active_window()
    if existing:
        existing.present()
        return
    win = Gtk.ApplicationWindow(application=application, title="热狗")
    win.set_default_size(480, 720)
    # TTS arrives asynchronously after the initiating gesture has expired.
    # WebKitGTK also checks the website policy even with the gesture setting off.
    policies = WebKit.WebsitePolicies(autoplay=WebKit.AutoplayPolicy.ALLOW)
    view = WebKit.WebView(website_policies=policies)
    view.mic_allowed = login or (grant.is_file() and not grant.is_symlink())
    def reset_mic(manager, message):
        if view.get_uri() != home:
            return
        view.mic_allowed = False
        try:
            grant.unlink(missing_ok=True)
            # Drop the current page's media grants as well as the saved choice.
            view.reload()
        except OSError:
            alert = Gtk.MessageDialog(transient_for=win, modal=True,
                buttons=Gtk.ButtonsType.OK, text="无法清除授权，请检查数据目录的写入权限。")
            alert.connect("response", lambda prompt, _: prompt.destroy())
            alert.present()
    manager = view.get_user_content_manager()
    def exit_window(manager, message):
        if view.get_uri() == home:
            win.close()
    manager.connect("script-message-received::closeHotDog", exit_window)
    manager.register_script_message_handler("closeHotDog", None)
    manager.connect("script-message-received::resetHotDogMic", reset_mic)
    manager.register_script_message_handler("resetHotDogMic", None)
    settings = view.get_settings()
    settings.set_enable_media_stream(True)
    settings.set_media_playback_requires_user_gesture(False)
    view.connect("permission-request", permission)
    view.connect("decide-policy", navigation)
    win.set_child(view)
    win.maximize()
    win.present()
    view.load_uri(home)


def navigation(view, decision, kind):
    if kind == WebKit.PolicyDecisionType.NEW_WINDOW_ACTION:
        decision.ignore()
        return True
    if kind == WebKit.PolicyDecisionType.NAVIGATION_ACTION:
        if decision.get_navigation_action().get_request().get_uri() != home:
            decision.ignore()
            return True
    return False


def permission(view, request):
    if (view.get_uri() != home or not isinstance(request, WebKit.UserMediaPermissionRequest)
            or not WebKit.user_media_permission_is_for_audio_device(request)
            or WebKit.user_media_permission_is_for_video_device(request)
            or WebKit.user_media_permission_is_for_display_device(request)):
        request.deny()
        return True
    # The login option explicitly asks to open this bundled page's microphone.
    if view.mic_allowed:
        request.allow()
        return True
    dialog = Gtk.MessageDialog(transient_for=view.get_root(), modal=True,
        text="允许热狗使用麦克风吗？",
        secondary_text="选择始终允许后，可在设置的语音对话中重置授权。")
    dialog.add_button("拒绝", Gtk.ResponseType.NO)
    dialog.add_button("仅本次", Gtk.ResponseType.YES)
    dialog.add_button("始终允许", Gtk.ResponseType.ACCEPT)
    def answer(prompt, response):
        view.mic_allowed = response in (Gtk.ResponseType.YES, Gtk.ResponseType.ACCEPT) and view.get_uri() == home
        if view.mic_allowed:
            if response == Gtk.ResponseType.ACCEPT:
                try:
                    grant.touch(mode=0o600, exist_ok=False)
                except OSError:
                    print("无法保存麦克风授权，仅本次有效", file=sys.stderr)
            request.allow()
        else:
            request.deny()
        prompt.destroy()
    dialog.connect("response", answer)
    dialog.present()
    return True


app.connect("activate", activate)
sys.exit(app.run([sys.argv[0]]))
