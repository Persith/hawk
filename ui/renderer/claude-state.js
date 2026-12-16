/* Claude Code session state machine. No DOM: runs in the renderer and in node (scripts/test-state.js). */
(function (root) {
  const PHASE_OF = {
    Read: 'read', Grep: 'read', Glob: 'read', LS: 'read', WebFetch: 'read', WebSearch: 'read',
    Edit: 'edit', MultiEdit: 'edit', Write: 'edit', NotebookEdit: 'edit',
    Bash: 'run', PowerShell: 'run',
    apply_patch: 'edit', // Codex (GPT Codex card); its shell tool also comes as "Bash"
  };
  // Sessions with no event for this long are dropped (unless working or waiting for you).
  const STALE_MS = 12 * 3600 * 1000;

  // "tarefas hoje" survives restarts: { day, n } in localStorage (renderer only; node tests have none).
  function loadJobs(key, today) {
    try {
      const j = key && root.localStorage ? JSON.parse(root.localStorage.getItem(key)) : null;
      if (j && j.day === today && Number.isFinite(j.n)) return j.n;
    } catch { /* missing or corrupt: start at 0 */ }
    return 0;
  }
  function saveJobs(key, day, n) {
    try { if (key && root.localStorage) root.localStorage.setItem(key, JSON.stringify({ day, n })); } catch { /* not persisted */ }
  }

  function describe(input) {
    return input.command || input.file_path || input.notebook_path || input.url || input.pattern || input.description || '';
  }

  function createClaudeState(now = Date.now, storageKey = null) {
    const sessions = new Map();
    let current = null;
    let pinned = null; // session id chosen in the session list
    let jobsDay = new Date(now()).toDateString();
    let jobsToday = loadJobs(storageKey, jobsDay);

    function prune() {
      const cutoff = now() - STALE_MS;
      sessions.forEach((s, id) => {
        if (s.last < cutoff && s.state !== 'working' && s.state !== 'attention') drop(id);
      });
    }

    function drop(id) {
      const s = sessions.get(id);
      sessions.delete(id);
      if (current === s) current = null;
      if (pinned === id) pinned = null;
    }

    function session(evt) {
      const id = evt.session_id || 'default';
      if (!sessions.has(id)) {
        prune();
        sessions.set(id, { id, state: 'idle', phases: new Set() });
      }
      const s = sessions.get(id);
      if (evt.cwd) s.project = evt.cwd.split(/[\\/]/).filter(Boolean).pop();
      s.last = now();
      current = s;
      return s;
    }

    function startWork(s, prompt) {
      Object.assign(s, {
        state: 'working', started: now(), finished: null, phases: new Set(),
        phase: null, tool: null, target: null, detail: null, message: null, permission: null, question: null,
      });
      if (prompt != null) s.prompt = prompt;
    }

    // A tool event after a permission prompt continues the same job; anything else starts one.
    function resume(s) {
      if (s.state === 'attention') { s.state = 'working'; s.permission = null; s.question = null; }
      else if (s.state !== 'working') startWork(s, null);
    }

    function bumpJobs() {
      const today = new Date(now()).toDateString();
      if (today !== jobsDay) { jobsDay = today; jobsToday = 0; }
      jobsToday += 1;
      saveJobs(storageKey, jobsDay, jobsToday);
    }

    /** Applies one hook payload. Returns false for events that change nothing. */
    function handle(evt) {
      if (evt.hook_event_name === 'SessionEnd') {
        const id = evt.session_id || 'default';
        if (!sessions.has(id)) return false;
        drop(id);
        return true;
      }
      const s = session(evt);
      switch (evt.hook_event_name) {
        case 'UserPromptSubmit':
          startWork(s, evt.prompt || '');
          return true;
        case 'PreToolUse': {
          if (evt.hawk_question_id) {
            // AskUserQuestion held by Hawk (main.js): your turn to pick an alternative in the panel
            if (s.state !== 'working' && s.state !== 'attention') startWork(s, null);
            const qs = ((evt.tool_input || {}).questions || []).filter((q) => q && q.question);
            if (!qs.length) return false;
            s.state = 'attention';
            s.question = { id: evt.hawk_question_id, questions: qs };
            s.message = qs[0].question;
            return true;
          }
          // the plain PreToolUse of the same AskUserQuestion call must not end the question
          if (evt.tool_name === 'AskUserQuestion' && s.question) return false;
          resume(s);
          const input = evt.tool_input || {};
          s.tool = evt.tool_name;
          s.phase = PHASE_OF[evt.tool_name] || s.phase;
          if (s.phase) s.phases.add(s.phase);
          s.target = input.file_path || input.notebook_path || input.path || input.pattern || input.url || input.description || '';
          // Codex apply_patch: the file is inside the patch text ("*** Update File: src/app.js")
          if (!s.target && evt.tool_name === 'apply_patch') {
            const m = /\*\*\* (?:Update|Add|Delete) File: (.+)/.exec(String(input.command || ''));
            if (m) s.target = m[1].trim();
          }
          s.detail = input.new_string || input.content || input.command || input.pattern || input.query || '';
          return true;
        }
        case 'PostToolUse':
          resume(s);
          return true;
        case 'PermissionRequest': {
          // Hawk holds this request open (main.js) until you click Permitir / Negar / Terminal.
          if (s.state !== 'working' && s.state !== 'attention') startWork(s, null);
          const input = evt.tool_input || {};
          s.state = 'attention';
          s.permission = evt.hawk_request_id ? { id: evt.hawk_request_id, tool: evt.tool_name, what: describe(input) } : null;
          s.message = `${evt.tool_name || 'Ferramenta'} precisa da sua permissão`;
          return true;
        }
        case 'Notification':
          // Idle reminders ("waiting for your input") also arrive here; only a running job can need you.
          if (s.state !== 'working' || evt.notification_type === 'idle_prompt') return false;
          s.state = 'attention';
          s.message = evt.message || 'O Claude precisa de você';
          return true;
        case 'Stop':
          s.state = 'done';
          s.finished = now();
          s.phases.add('done');
          s.phase = 'done';
          s.permission = null;
          s.question = null;
          s.message = evt.last_assistant_message || s.message;
          bumpJobs();
          return true;
        default:
          return false;
      }
    }

    /**
     * A held permission request / question was answered (decision truthy) or released to the terminal (null).
     * Returns true if a session changed.
     */
    function closePermission(id, decision) {
      for (const s of sessions.values()) {
        const mine = (s.permission && s.permission.id === id) || (s.question && s.question.id === id);
        if (!mine) continue;
        s.permission = null;
        s.question = null;
        // answered in the panel: Claude carries on. Released: the terminal now asks, still your turn.
        if (decision && s.state === 'attention') s.state = 'working';
        else if (!decision) s.message = 'Responda no terminal do Claude';
        return true;
      }
      return false;
    }

    /** done → seen ("you looked"). Returns true if any session changed. */
    function markSeen() {
      let changed = false;
      sessions.forEach((s) => { if (s.state === 'done') { s.state = 'seen'; changed = true; } });
      return changed;
    }

    function clearSeen() {
      sessions.forEach((s) => { if (s.state === 'seen') s.state = 'idle'; });
    }

    function aggregate() {
      const states = [...sessions.values()].map((s) => s.state);
      return ['attention', 'working', 'done', 'seen'].find((st) => states.includes(st)) || 'idle';
    }

    // A session waiting for you always wins; otherwise the one picked in the list, otherwise the busiest.
    function focus() {
      const st = aggregate();
      const p = pinned && sessions.get(pinned);
      if (p && (st !== 'attention' || p.state === 'attention')) return p;
      if (current && current.state === st) return current;
      return [...sessions.values()].find((s) => s.state === st) || current;
    }

    function select(id) { if (sessions.has(id)) pinned = id; }

    /** Every session, most recent first. */
    function list() { return [...sessions.values()].sort((a, b) => b.last - a.last); }

    return {
      handle, closePermission, markSeen, clearSeen, aggregate, focus, select, list,
      get jobsToday() { return jobsToday; },
    };
  }

  if (typeof module !== 'undefined' && module.exports) module.exports = { createClaudeState };
  else root.createClaudeState = createClaudeState;
})(this);
