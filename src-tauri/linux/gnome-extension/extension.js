import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';

const IFACE_XML = `
<node>
  <interface name="com.assistentehawk.HawkShell">
    <method name="Ping">
      <arg type="s" direction="out" name="version"/>
    </method>
    <method name="SetGeometry">
      <arg type="s" direction="in" name="title"/>
      <arg type="i" direction="in" name="x"/>
      <arg type="i" direction="in" name="y"/>
      <arg type="i" direction="in" name="w"/>
      <arg type="i" direction="in" name="h"/>
      <arg type="b" direction="out" name="ok"/>
      <arg type="i" direction="out" name="actualX"/>
      <arg type="i" direction="out" name="actualY"/>
      <arg type="i" direction="out" name="actualW"/>
      <arg type="i" direction="out" name="actualH"/>
    </method>
    <method name="GetGeometry">
      <arg type="s" direction="in" name="title"/>
      <arg type="b" direction="out" name="found"/>
      <arg type="i" direction="out" name="x"/>
      <arg type="i" direction="out" name="y"/>
      <arg type="i" direction="out" name="w"/>
      <arg type="i" direction="out" name="h"/>
    </method>
    <method name="IsAbove">
      <arg type="s" direction="in" name="title"/>
      <arg type="b" direction="out" name="above"/>
    </method>
    <method name="SetGameMode">
      <arg type="b" direction="in" name="enabled"/>
      <arg type="b" direction="out" name="ok"/>
    </method>
  </interface>
</node>`;

export default class HawkShellExtension extends Extension {
    enable() {
        this._gameMode = false;
        this._gameHidden = false;
        this._focusWin = null;
        this._focusFsId = 0;

        this._dbus = Gio.DBusExportedObject.wrapJSObject(IFACE_XML, this);
        this._dbus.export(Gio.DBus.session, '/com/assistentehawk/HawkShell');
        this._ownerId = Gio.DBus.session.own_name(
            'com.assistentehawk.HawkShell',
            Gio.BusNameOwnerFlags.NONE,
            null,
            null
        );

        this._createdId = global.display.connect('window-created', (_display, win) => {
            this._applyIfHawk(win);
            const titleId = win.connect('notify::title', () => {
                if (this._applyIfHawk(win) && titleId) {
                    try { win.disconnect(titleId); } catch (_) {}
                }
            });
        });

        this._focusId = global.display.connect('notify::focus-window', () => {
            this._updateGameMode();
        });

        for (const actor of global.get_window_actors()) {
            if (actor.meta_window) this._applyIfHawk(actor.meta_window);
        }
    }

    disable() {
        this._disconnectFocus();
        if (this._focusId) {
            global.display.disconnect(this._focusId);
            this._focusId = 0;
        }
        if (this._createdId) {
            global.display.disconnect(this._createdId);
            this._createdId = 0;
        }
        this._gameMode = false;
        this._gameHidden = false;
        if (this._ownerId) {
            Gio.DBus.session.unown_name(this._ownerId);
            this._ownerId = 0;
        }
        if (this._dbus) {
            this._dbus.unexport();
            this._dbus = null;
        }
    }

    _disconnectFocus() {
        if (this._focusWin && this._focusFsId) {
            try { this._focusWin.disconnect(this._focusFsId); } catch (_) {}
        }
        this._focusWin = null;
        this._focusFsId = 0;
    }

    _isFocusFullscreenOnHawkMonitor() {
        const focus = global.display.focus_window;
        if (!focus || focus.minimized || this._isHawkWindow(focus)) return false;
        const isFs = typeof focus.is_fullscreen === 'function' ? focus.is_fullscreen() : Boolean(focus.fullscreen);
        if (!isFs) return false;
        const hawk = this._findWindow('Hawk');
        return hawk ? focus.get_monitor() === hawk.get_monitor() : true;
    }

    _syncFocusSignal() {
        const focus = global.display.focus_window || null;
        if (focus === this._focusWin) return;
        this._disconnectFocus();
        if (focus) {
            this._focusWin = focus;
            this._focusFsId = focus.connect('notify::fullscreen', () => this._updateGameMode());
        }
    }

    _updateGameMode() {
        this._syncFocusSignal();
        const hide = this._gameMode && this._isFocusFullscreenOnHawkMonitor();
        if (hide === this._gameHidden) return;
        this._gameHidden = hide;
        for (const actor of global.get_window_actors()) {
            const win = actor.meta_window;
            if (!win || !this._isHawkWindow(win) || !this._shouldKeepOnTop(win)) continue;
            if (hide) {
                if (win.above) win.unmake_above();
            } else {
                if (!win.above) win.make_above();
            }
        }
    }

    _isHawkWindow(win, exactTitle = null) {
        if (!win) return false;
        const wm = (win.get_wm_class() || '').toLowerCase();
        const title = win.get_title() || '';
        const looksHawk = wm === 'hawk' || wm === 'local.hawk' || title === 'Hawk' || title.startsWith('Hawk ·');
        if (!looksHawk) return false;
        if (exactTitle && exactTitle.length > 0) {
            return title === exactTitle;
        }
        return true;
    }

    _shouldKeepOnTop(win) {
        const title = win.get_title() || '';
        return title === 'Hawk' || title.startsWith('Hawk · Nota') || title.startsWith('Hawk · Cor') || title.startsWith('Hawk · Captura');
    }

    _applyIfHawk(win) {
        if (!this._isHawkWindow(win)) return false;
        if (this._shouldKeepOnTop(win)) {
            if (this._gameHidden) {
                if (win.above) win.unmake_above();
            } else if (!win.above) {
                win.make_above();
            }
            if (!win.on_all_workspaces) win.stick();
        }
        return true;
    }

    _findWindow(title) {
        for (const actor of global.get_window_actors()) {
            const win = actor.meta_window;
            if (win && this._isHawkWindow(win, title)) {
                return win;
            }
        }
        return null;
    }

    Ping() {
        return '1';
    }

    SetGeometry(title, x, y, w, h) {
        const win = this._findWindow(title || 'Hawk');
        if (!win) return [false, 0, 0, 0, 0];
        if (!this._gameHidden && !win.above) win.make_above();
        if (!win.on_all_workspaces) win.stick();
        try {
            if (w > 0 && h > 0) {
                win.move_resize_frame(true, x, y, w, h);
            } else {
                win.move_frame(true, x, y);
            }
        } catch (_) {
            return [false, 0, 0, 0, 0];
        }
        const r = win.get_frame_rect();
        return [true, Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)];
    }

    GetGeometry(title) {
        const win = this._findWindow(title || 'Hawk');
        if (!win) return [false, 0, 0, 0, 0];
        const r = win.get_frame_rect();
        return [true, Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)];
    }

    IsAbove(title) {
        const win = this._findWindow(title || 'Hawk');
        if (!win) return false;
        return Boolean(win.above);
    }

    SetGameMode(enabled) {
        this._gameMode = Boolean(enabled);
        this._updateGameMode();
        return true;
    }
}
