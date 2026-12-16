if (!window.devkit) window.devkit = { copy: (t) => navigator.clipboard.writeText(t).then(() => true, () => false), close: () => window.close() };

(function () {
  'use strict';

  // --- Crypto randomness ---
  function randInt(max) {
    if (max <= 1) return 0;
    const limit = Math.floor(0x100000000 / max) * max;
    const buf = new Uint32Array(1);
    let r;
    do {
      crypto.getRandomValues(buf);
      r = buf[0];
    } while (r >= limit);
    return r % max;
  }

  function pick(arr) {
    return arr[randInt(arr.length)];
  }

  // --- CPF ---
  const UF_REGION = {
    RS: 0,
    DF: 1, GO: 1, MS: 1, MT: 1, TO: 1,
    AC: 2, AM: 2, AP: 2, PA: 2, RO: 2, RR: 2,
    CE: 3, MA: 3, PI: 3,
    AL: 4, PB: 4, PE: 4, RN: 4,
    BA: 5, SE: 5,
    MG: 6,
    ES: 7, RJ: 7,
    SP: 8,
    PR: 9, SC: 9
  };

  function calcCpfDigit(digits, startWeight) {
    let sum = 0;
    for (let i = 0; i < digits.length; i++) {
      sum += digits[i] * (startWeight - i);
    }
    const rem = sum % 11;
    return rem < 2 ? 0 : 11 - rem;
  }

  function formatCpf(raw) {
    return raw.slice(0, 3) + '.' + raw.slice(3, 6) + '.' + raw.slice(6, 9) + '-' + raw.slice(9, 11);
  }

  function generateCpf(masked, uf) {
    const region = uf && Object.prototype.hasOwnProperty.call(UF_REGION, uf) ? UF_REGION[uf] : null;
    while (true) {
      const d = [];
      for (let i = 0; i < 8; i++) d.push(randInt(10));
      d.push(region !== null ? region : randInt(10));
      d.push(calcCpfDigit(d, 10));
      d.push(calcCpfDigit(d, 11));
      const raw = d.join('');
      if (!/^(\d)\1{10}$/.test(raw)) {
        return masked ? formatCpf(raw) : raw;
      }
    }
  }

  function validateCpf(input) {
    const trimmed = String(input).trim();
    if (!trimmed || /[^0-9.\-\s]/.test(trimmed)) return false;
    const raw = trimmed.replace(/[.\-\s]/g, '');
    if (!/^\d{11}$/.test(raw) || /^(\d)\1{10}$/.test(raw)) return false;
    const d = raw.split('').map(Number);
    const dv1 = calcCpfDigit(d.slice(0, 9), 10);
    if (d[9] !== dv1) return false;
    const dv2 = calcCpfDigit(d.slice(0, 10), 11);
    return d[10] === dv2;
  }

  // --- CNPJ (numeric & alphanumeric) ---
  const CNPJ_W1 = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
  const CNPJ_W2 = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
  const ALNUM_CHARS = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ';
  const ALPHA_ONLY = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';

  function calcCnpjDigit(chars, weights) {
    let sum = 0;
    for (let i = 0; i < weights.length; i++) {
      sum += (chars.charCodeAt(i) - 48) * weights[i];
    }
    const rem = sum % 11;
    return rem < 2 ? 0 : 11 - rem;
  }

  function formatCnpj(raw) {
    return raw.slice(0, 2) + '.' + raw.slice(2, 5) + '.' + raw.slice(5, 8) + '/' + raw.slice(8, 12) + '-' + raw.slice(12, 14);
  }

  function generateCnpj(masked, alpha) {
    while (true) {
      let root = '';
      if (alpha) {
        for (let i = 0; i < 8; i++) root += ALNUM_CHARS[randInt(ALNUM_CHARS.length)];
        // Ensure at least one letter when generating alphanumeric format
        if (!/[A-Z]/.test(root)) {
          const pos = randInt(8);
          root = root.slice(0, pos) + ALPHA_ONLY[randInt(ALPHA_ONLY.length)] + root.slice(pos + 1);
        }
      } else {
        for (let i = 0; i < 8; i++) root += String(randInt(10));
      }
      if (/^([0-9A-Z])\1{7}$/.test(root)) continue;
      const base12 = root + '0001';
      const dv1 = calcCnpjDigit(base12, CNPJ_W1);
      const base13 = base12 + dv1;
      const dv2 = calcCnpjDigit(base13, CNPJ_W2);
      const raw = base13 + dv2;
      return masked ? formatCnpj(raw) : raw;
    }
  }

  function validateCnpj(input) {
    const trimmed = String(input).trim();
    if (!trimmed || /[^0-9A-Za-z.\-/\s]/.test(trimmed)) return false;
    const raw = trimmed.toUpperCase().replace(/[.\-/\s]/g, '');
    if (!/^[0-9A-Z]{12}[0-9]{2}$/.test(raw)) return false;
    if (/^([0-9A-Z])\1{13}$/.test(raw)) return false;
    const dv1 = calcCnpjDigit(raw.slice(0, 12), CNPJ_W1);
    if (Number(raw[12]) !== dv1) return false;
    const dv2 = calcCnpjDigit(raw.slice(0, 13), CNPJ_W2);
    return Number(raw[13]) === dv2;
  }

  // --- Placa de veiculo ---
  function randLetter() {
    return ALPHA_ONLY[randInt(ALPHA_ONLY.length)];
  }

  function oldToMercosul(cleanOld) {
    // 2nd digit (index 4) maps 0..9 -> A..J
    const digit = Number(cleanOld[4]);
    return cleanOld.slice(0, 4) + String.fromCharCode(65 + digit) + cleanOld.slice(5);
  }

  function generatePlaca(mode, withHyphen) {
    const l1 = randLetter();
    const l2 = randLetter();
    const l3 = randLetter();
    if (mode === 'antiga') {
      const digits = String(randInt(10)) + randInt(10) + randInt(10) + randInt(10);
      const clean = l1 + l2 + l3 + digits;
      return {
        value: withHyphen ? clean.slice(0, 3) + '-' + clean.slice(3) : clean,
        mercosul: oldToMercosul(clean)
      };
    }
    const merc = l1 + l2 + l3 + randInt(10) + randLetter() + randInt(10) + randInt(10);
    return { value: merc, mercosul: null };
  }

  function validatePlaca(input) {
    const norm = String(input).trim().toUpperCase();
    if (/^[A-Z]{3}-?[0-9][A-Z][0-9]{2}$/.test(norm)) {
      return { valid: true, kind: 'Mercosul' };
    }
    if (/^[A-Z]{3}-?[0-9]{4}$/.test(norm)) {
      return { valid: true, kind: 'Antiga' };
    }
    return { valid: false, kind: null };
  }

  // --- Cartao do SUS (CNS) ---
  function formatCns(raw) {
    return raw.slice(0, 3) + ' ' + raw.slice(3, 7) + ' ' + raw.slice(7, 11) + ' ' + raw.slice(11, 15);
  }

  function generateCns(type, withSpaces) {
    let raw;
    if (type === 'prov') {
      const firstOpts = ['7', '8', '9'];
      while (true) {
        let base = pick(firstOpts);
        for (let i = 1; i < 14; i++) base += String(randInt(10));
        let sum = 0;
        for (let i = 0; i < 14; i++) sum += Number(base[i]) * (15 - i);
        const dv = (11 - (sum % 11)) % 11;
        if (dv < 10) {
          raw = base + dv;
          break;
        }
      }
    } else {
      const firstOpts = ['1', '2'];
      let base = pick(firstOpts);
      for (let i = 1; i < 11; i++) base += String(randInt(10));
      let sum = 0;
      for (let i = 0; i < 11; i++) sum += Number(base[i]) * (15 - i);
      let resto = sum % 11;
      let dv = 11 - resto;
      if (dv === 11) dv = 0;
      if (dv === 10) {
        sum += 2;
        resto = sum % 11;
        dv = 11 - resto;
        raw = base + '001' + dv;
      } else {
        raw = base + '000' + dv;
      }
    }
    return withSpaces ? formatCns(raw) : raw;
  }

  function validateCns(input) {
    const trimmed = String(input).trim();
    if (!trimmed || /[^0-9\s]/.test(trimmed)) return false;
    const raw = trimmed.replace(/\s+/g, '');
    if (!/^\d{15}$/.test(raw)) return false;
    const first = raw[0];
    if (first !== '1' && first !== '2' && first !== '7' && first !== '8' && first !== '9') {
      return false;
    }
    let sum = 0;
    for (let i = 0; i < 15; i++) {
      sum += Number(raw[i]) * (15 - i);
    }
    return sum % 11 === 0;
  }

  // --- Cartao de credito ---
  const CARD_BRANDS = {
    visa: { label: 'Visa', len: 16, prefixes: ['4'] },
    mastercard: { label: 'Mastercard', len: 16, prefixes: buildMastercardPrefixes() },
    amex: { label: 'American Express', len: 15, prefixes: ['34', '37'] },
    elo: { label: 'Elo', len: 16, prefixes: ['636368', '438935', '504175', '451416', '636297', '506699', '509000'] },
    hipercard: { label: 'Hipercard', len: 16, prefixes: ['606282'] },
    diners: { label: 'Diners Club', len: 14, prefixes: ['36', '300', '301', '302', '303', '304', '305'] }
  };

  // Detection order checks longer/specific prefixes (Elo starts with 4/5/6) before Visa
  const BRAND_DETECT_ORDER = ['elo', 'hipercard', 'mastercard', 'amex', 'diners', 'visa'];

  function buildMastercardPrefixes() {
    const list = [];
    for (let p = 51; p <= 55; p++) list.push(String(p));
    for (let p = 2221; p <= 2720; p++) list.push(String(p));
    return list;
  }

  const FIRST_NAMES = [
    'ANA', 'BRUNO', 'CAMILA', 'DANIEL', 'EDUARDO', 'FERNANDA', 'GABRIEL', 'HELENA',
    'IGOR', 'JULIANA', 'LUCAS', 'MARIANA', 'NICOLAS', 'OLIVIA', 'PEDRO', 'RAFAEL',
    'SOFIA', 'THIAGO', 'BEATRIZ', 'MATEUS'
  ];
  const LAST_NAMES = [
    'SILVA', 'SANTOS', 'OLIVEIRA', 'SOUZA', 'PEREIRA', 'COSTA', 'RODRIGUES', 'ALMEIDA',
    'NASCIMENTO', 'LIMA', 'ARAUJO', 'FERNANDES', 'CARVALHO', 'GOMES', 'MARTINS', 'ROCHA',
    'RIBEIRO', 'ALVES', 'MONTEIRO', 'MENDES'
  ];

  function luhnCheckDigit(partial) {
    let sum = 0;
    let dbl = true;
    for (let i = partial.length - 1; i >= 0; i--) {
      let n = Number(partial[i]);
      if (dbl) {
        n *= 2;
        if (n > 9) n -= 9;
      }
      sum += n;
      dbl = !dbl;
    }
    return (10 - (sum % 10)) % 10;
  }

  function luhnValid(digits) {
    let sum = 0;
    let dbl = false;
    for (let i = digits.length - 1; i >= 0; i--) {
      let n = Number(digits[i]);
      if (dbl) {
        n *= 2;
        if (n > 9) n -= 9;
      }
      sum += n;
      dbl = !dbl;
    }
    return sum % 10 === 0;
  }

  function formatCardNumber(digits) {
    if (digits.length === 15) {
      return digits.slice(0, 4) + ' ' + digits.slice(4, 10) + ' ' + digits.slice(10, 15);
    }
    if (digits.length === 14) {
      return digits.slice(0, 4) + ' ' + digits.slice(4, 10) + ' ' + digits.slice(10, 14);
    }
    return digits.replace(/(\d{4})(?=\d)/g, '$1 ');
  }

  function detectCardBrand(digits) {
    for (let i = 0; i < BRAND_DETECT_ORDER.length; i++) {
      const key = BRAND_DETECT_ORDER[i];
      const spec = CARD_BRANDS[key];
      if (digits.length !== spec.len) continue;
      for (let j = 0; j < spec.prefixes.length; j++) {
        if (digits.startsWith(spec.prefixes[j])) return spec.label;
      }
    }
    return null;
  }

  function generateCard(brandKey) {
    const spec = CARD_BRANDS[brandKey] || CARD_BRANDS.visa;
    const prefix = pick(spec.prefixes);
    let body = prefix;
    while (body.length < spec.len - 1) {
      body += String(randInt(10));
    }
    const raw = body + luhnCheckDigit(body);
    const holder = pick(FIRST_NAMES) + ' ' + pick(LAST_NAMES);
    const month = String(randInt(12) + 1).padStart(2, '0');
    const year = String((new Date().getFullYear() + randInt(6) + 1) % 100).padStart(2, '0');
    const cvvLen = brandKey === 'amex' ? 4 : 3;
    let cvv = '';
    for (let i = 0; i < cvvLen; i++) cvv += String(randInt(10));
    return {
      brand: spec.label,
      raw: raw,
      formatted: formatCardNumber(raw),
      holder: holder,
      expiry: month + '/' + year,
      cvv: cvv
    };
  }

  function validateCard(input) {
    const trimmed = String(input).trim();
    if (!trimmed || /[^0-9\s\-]/.test(trimmed)) return { valid: false, brand: null };
    const digits = trimmed.replace(/[\s\-]/g, '');
    if (!/^\d{14,16}$/.test(digits)) return { valid: false, brand: null };
    if (!luhnValid(digits)) return { valid: false, brand: null };
    const brand = detectCardBrand(digits);
    if (!brand) return { valid: false, brand: null };
    return { valid: true, brand: brand };
  }

  // --- Character counter ---
  const graphemeSegmenter = (typeof Intl !== 'undefined' && Intl.Segmenter)
    ? new Intl.Segmenter('pt-BR', { granularity: 'grapheme' })
    : null;
  const utf8Encoder = new TextEncoder();

  function analyzeText(text) {
    let chars = 0;
    let noSpaces = 0;
    if (graphemeSegmenter) {
      for (const seg of graphemeSegmenter.segment(text)) {
        chars++;
        if (!/^\s+$/.test(seg.segment)) noSpaces++;
      }
    } else {
      for (const ch of text) {
        chars++;
        if (!/^\s+$/.test(ch)) noSpaces++;
      }
    }
    const trimmed = text.trim();
    const words = trimmed ? trimmed.split(/\s+/).length : 0;
    const lines = text === '' ? 0 : text.split(/\r\n|\r|\n/).length;
    const paragraphs = trimmed === '' ? 0 : trimmed.split(/\r?\n\s*\r?\n+/).length;
    const bytes = utf8Encoder.encode(text).length;
    let reading;
    if (words === 0) {
      reading = '0 min de leitura';
    } else if (words < 200) {
      reading = '< 1 min de leitura';
    } else {
      reading = '~' + Math.round(words / 200) + ' min de leitura';
    }
    return { chars, noSpaces, words, lines, paragraphs, bytes, reading };
  }

  // --- Myers O(ND) linear-space diff ---
  function findMiddleSnake(a, a0, N, b, b0, M, vf, vb, offset) {
    const delta = N - M;
    const odd = (delta & 1) !== 0;
    const maxD = Math.ceil((N + M) / 2);

    vf[offset + 1] = 0;
    vb[offset + 1] = 0;

    for (let d = 0; d <= maxD; d++) {
      // Forward step
      for (let k = -d; k <= d; k += 2) {
        const down = k === -d || (k !== d && vf[offset + k - 1] < vf[offset + k + 1]);
        const kPrev = down ? k + 1 : k - 1;
        const xStart = down ? vf[offset + kPrev] : vf[offset + kPrev] + 1;
        const yStart = xStart - k;
        let x = xStart;
        let y = yStart;
        while (x < N && y < M && a[a0 + x] === b[b0 + y]) {
          x++;
          y++;
        }
        vf[offset + k] = x;

        if (odd) {
          const c = delta - k;
          if (c >= -(d - 1) && c <= d - 1 && x + vb[offset + c] >= N) {
            return {
              x: xStart,
              y: yStart,
              u: x,
              v: y
            };
          }
        }
      }

      // Backward step
      for (let c = -d; c <= d; c += 2) {
        const up = c === -d || (c !== d && vb[offset + c - 1] < vb[offset + c + 1]);
        const cPrev = up ? c + 1 : c - 1;
        const bxStart = up ? vb[offset + cPrev] : vb[offset + cPrev] + 1;
        const byStart = bxStart - c;
        let bx = bxStart;
        let by = byStart;
        while (bx < N && by < M && a[a0 + N - 1 - bx] === b[b0 + M - 1 - by]) {
          bx++;
          by++;
        }
        vb[offset + c] = bx;

        if (!odd) {
          const k = delta - c;
          if (k >= -d && k <= d && vf[offset + k] + bx >= N) {
            return {
              x: N - bx,
              y: M - by,
              u: N - bxStart,
              v: M - byStart
            };
          }
        }
      }
    }
    return null;
  }

  function myersDiff(a, b) {
    const ops = [];
    const maxLen = a.length + b.length;
    if (maxLen === 0) return ops;

    const vf = new Int32Array(2 * maxLen + 3);
    const vb = new Int32Array(2 * maxLen + 3);

    function recurse(a0, a1, b0, b1) {
      // Trim common prefix and suffix to keep recursion small
      while (a0 < a1 && b0 < b1 && a[a0] === b[b0]) {
        ops.push({ type: 'eq', aIdx: a0, bIdx: b0 });
        a0++;
        b0++;
      }
      const suffix = [];
      while (a0 < a1 && b0 < b1 && a[a1 - 1] === b[b1 - 1]) {
        a1--;
        b1--;
        suffix.push({ type: 'eq', aIdx: a1, bIdx: b1 });
      }

      const N = a1 - a0;
      const M = b1 - b0;

      if (N === 0) {
        for (let j = b0; j < b1; j++) ops.push({ type: 'add', bIdx: j });
      } else if (M === 0) {
        for (let i = a0; i < a1; i++) ops.push({ type: 'del', aIdx: i });
      } else {
        const offset = N + M + 1;
        const snake = findMiddleSnake(a, a0, N, b, b0, M, vf, vb, offset);
        if (!snake) {
          for (let i = a0; i < a1; i++) ops.push({ type: 'del', aIdx: i });
          for (let j = b0; j < b1; j++) ops.push({ type: 'add', bIdx: j });
        } else {
          recurse(a0, a0 + snake.x, b0, b0 + snake.y);
          for (let t = 0; t < snake.u - snake.x; t++) {
            ops.push({ type: 'eq', aIdx: a0 + snake.x + t, bIdx: b0 + snake.y + t });
          }
          recurse(a0 + snake.u, a1, b0 + snake.v, b1);
        }
      }

      for (let i = suffix.length - 1; i >= 0; i--) {
        ops.push(suffix[i]);
      }
    }

    recurse(0, a.length, 0, b.length);
    return ops;
  }

  function prepareLines(text, opts) {
    const rawLines = text === '' ? [] : text.split(/\r\n|\r|\n/);
    const out = [];
    for (let i = 0; i < rawLines.length; i++) {
      const raw = rawLines[i];
      if (opts.ignoreBlank && raw.trim() === '') continue;
      let key = raw;
      if (opts.ignoreTrim) key = key.trim();
      if (opts.ignoreCase) key = key.toLowerCase();
      out.push({ num: i + 1, raw, key });
    }
    return { totalLines: rawLines.length, items: out };
  }

  function computeLineDiff(leftText, rightText, opts) {
    const left = prepareLines(leftText, opts);
    const right = prepareLines(rightText, opts);
    const tooLarge = left.totalLines > 5000 || right.totalLines > 5000;

    const aKeys = left.items.map((x) => x.key);
    const bKeys = right.items.map((x) => x.key);
    const ops = myersDiff(aKeys, bKeys);

    // Pair consecutive deletions and insertions into modified rows
    const rows = [];
    let removed = 0;
    let added = 0;
    let altered = 0;

    let i = 0;
    while (i < ops.length) {
      if (ops[i].type === 'eq') {
        const lItem = left.items[ops[i].aIdx];
        const rItem = right.items[ops[i].bIdx];
        rows.push({ kind: 'eq', lNum: lItem.num, lText: lItem.raw, rNum: rItem.num, rText: rItem.raw });
        i++;
        continue;
      }

      const dels = [];
      const adds = [];
      while (i < ops.length && ops[i].type !== 'eq') {
        if (ops[i].type === 'del') dels.push(left.items[ops[i].aIdx]);
        else adds.push(right.items[ops[i].bIdx]);
        i++;
      }

      const paired = Math.min(dels.length, adds.length);
      for (let p = 0; p < paired; p++) {
        altered++;
        rows.push({
          kind: 'mod',
          lNum: dels[p].num,
          lText: dels[p].raw,
          rNum: adds[p].num,
          rText: adds[p].raw
        });
      }
      for (let p = paired; p < dels.length; p++) {
        removed++;
        rows.push({ kind: 'del', lNum: dels[p].num, lText: dels[p].raw });
      }
      for (let p = paired; p < adds.length; p++) {
        added++;
        rows.push({ kind: 'add', rNum: adds[p].num, rText: adds[p].raw });
      }
    }

    return { rows, removed, added, altered, tooLarge };
  }

  function tokenizeWords(line) {
    return line.match(/\S+|\s+/g) || [];
  }

  function renderWordDiffFragment(oldStr, newStr, side) {
    const frag = document.createDocumentFragment();
    const a = tokenizeWords(oldStr);
    const b = tokenizeWords(newStr);
    if (a.length + b.length > 600) {
      frag.appendChild(document.createTextNode(side === 'left' ? oldStr : newStr));
      return frag;
    }
    const ops = myersDiff(a, b);
    const targetType = side === 'left' ? 'del' : 'add';
    const cls = side === 'left' ? 'diff-w-del' : 'diff-w-add';

    for (let i = 0; i < ops.length; i++) {
      const op = ops[i];
      if (op.type === 'eq') {
        frag.appendChild(document.createTextNode(side === 'left' ? a[op.aIdx] : b[op.bIdx]));
      } else if (op.type === targetType) {
        const span = document.createElement('span');
        span.className = cls;
        span.textContent = side === 'left' ? a[op.aIdx] : b[op.bIdx];
        frag.appendChild(span);
      }
    }
    return frag;
  }

  if (typeof document !== 'undefined') {
  // --- UI wiring ---
  const TOOL_ORDER = ['cpf', 'cnpj', 'placa', 'cns', 'cartao', 'contador', 'comparador', 'qrcode']; // qrcode: devkit-qrcode.js adds its own button and section
  const TOOL_TITLES = {
    cpf: 'Gerador de CPF',
    cnpj: 'Gerador de CNPJ',
    placa: 'Placa de Veículo',
    cns: 'Cartão do SUS (CNS)',
    cartao: 'Cartão de Crédito',
    contador: 'Contador de Caracteres',
    comparador: 'Comparador de Textos',
    qrcode: 'Leitor de QR Code'
  };
  let activeTool = 'cpf';

  const segState = {
    'cpf-mask': '1',
    'cnpj-mode': 'num',
    'cnpj-mask': '1',
    'placa-mode': 'mercosul',
    'cns-type': 'def',
    'cns-space': '1',
    'cc-brand': 'visa',
    'diff-view': 'side'
  };

  let lastDiff = null;

  function $(id) {
    return document.getElementById(id);
  }

  function flashCopyButton(btn, text) {
    window.devkit.copy(text).then((ok) => {
      if (!ok) return;
      if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent;
      btn.textContent = 'Copiado';
      btn.classList.add('is-copied');
      clearTimeout(btn._copyTimer);
      btn._copyTimer = setTimeout(() => {
        btn.textContent = btn.dataset.origLabel;
        btn.classList.remove('is-copied');
      }, 1200);
    });
  }

  function clampQty(inputId) {
    const el = $(inputId);
    let n = parseInt(el.value, 10);
    if (!Number.isFinite(n) || n < 1) n = 1;
    if (n > 20) n = 20;
    el.value = String(n);
    return n;
  }

  function switchTool(tool) {
    if (TOOL_ORDER.indexOf(tool) === -1) return;
    activeTool = tool;
    const navButtons = document.querySelectorAll('#tools-nav .tool-btn');
    for (let i = 0; i < navButtons.length; i++) {
      const btn = navButtons[i];
      const match = btn.dataset.tool === tool;
      btn.classList.toggle('is-active', match);
      if (match) btn.setAttribute('aria-current', 'page');
      else btn.removeAttribute('aria-current');
    }
    const sections = document.querySelectorAll('.tool-section');
    for (let i = 0; i < sections.length; i++) {
      const sec = sections[i];
      const match = sec.dataset.tool === tool;
      sec.classList.toggle('is-active', match);
      sec.hidden = !match;
    }
    if (document.body.classList.contains('single-tool')) {
      const titleText = TOOL_TITLES[tool] || 'Kit Desenvolvedor';
      document.title = titleText;
      const titleEl = document.querySelector('.top .title b');
      if (titleEl) titleEl.textContent = titleText;
      const navIcon = document.querySelector(`#tools-nav .tool-btn[data-tool="${tool}"] svg`);
      const logoEl = document.querySelector('.top .logo');
      if (navIcon && logoEl) logoEl.replaceChildren(navIcon.cloneNode(true));
    }
    $('panel').scrollTop = 0;
    if (tool === 'comparador') syncDiffHeights();
  }

  function renderSimpleResults(listId, barId, countId, copyAllId, items) {
    const list = $(listId);
    const bar = $(barId);
    const countEl = $(countId);
    const copyAllBtn = $(copyAllId);

    list.textContent = '';
    const copyLines = [];

    for (let i = 0; i < items.length; i++) {
      const item = items[i];
      copyLines.push(item.copyText);

      const row = document.createElement('div');
      row.className = 'result-row';

      const main = document.createElement('div');
      main.className = 'result-main';

      const val = document.createElement('span');
      val.className = 'result-val';
      val.textContent = item.value;
      main.appendChild(val);

      if (item.extra) {
        const extra = document.createElement('span');
        extra.className = 'result-extra';
        extra.textContent = item.extra;
        main.appendChild(extra);
      }

      const btn = document.createElement('button');
      btn.className = 'btn btn-sm';
      btn.type = 'button';
      btn.textContent = 'Copiar';
      btn.addEventListener('click', () => flashCopyButton(btn, item.copyText));

      row.appendChild(main);
      row.appendChild(btn);
      list.appendChild(row);
    }

    if (items.length > 1) {
      bar.classList.remove('is-hidden');
      countEl.textContent = items.length + ' itens gerados';
      copyAllBtn.dataset.payload = copyLines.join('\n');
    } else {
      bar.classList.add('is-hidden');
      copyAllBtn.dataset.payload = '';
    }
  }

  function renderCardResults(cards) {
    const list = $('cc-list');
    const bar = $('cc-all-bar');
    const countEl = $('cc-count');
    const copyAllBtn = $('cc-copy-all');

    list.textContent = '';
    const allLines = [];

    for (let i = 0; i < cards.length; i++) {
      const c = cards[i];
      const fullLine = [c.formatted, c.holder, c.expiry, c.cvv].join(';');
      allLines.push(fullLine);

      const row = document.createElement('div');
      row.className = 'cc-row';

      const cardEl = document.createElement('div');
      cardEl.className = 'cc-card';

      const top = document.createElement('div');
      top.className = 'cc-top';
      const brand = document.createElement('span');
      brand.className = 'cc-brand';
      brand.textContent = c.brand;
      top.appendChild(brand);

      const num = document.createElement('div');
      num.className = 'cc-num';
      num.textContent = c.formatted;

      const bottom = document.createElement('div');
      bottom.className = 'cc-bottom';
      const holder = document.createElement('span');
      holder.className = 'cc-holder';
      holder.textContent = c.holder;

      const meta = document.createElement('span');
      meta.className = 'cc-meta';
      const exp = document.createElement('span');
      exp.textContent = c.expiry;
      const cvv = document.createElement('span');
      cvv.textContent = 'CVV ' + c.cvv;
      meta.appendChild(exp);
      meta.appendChild(cvv);

      bottom.appendChild(holder);
      bottom.appendChild(meta);

      cardEl.appendChild(top);
      cardEl.appendChild(num);
      cardEl.appendChild(bottom);

      const actions = document.createElement('div');
      actions.className = 'cc-actions';

      const btnNum = document.createElement('button');
      btnNum.className = 'btn btn-sm';
      btnNum.type = 'button';
      btnNum.textContent = 'Copiar número';
      btnNum.addEventListener('click', () => flashCopyButton(btnNum, c.raw));

      const btnAll = document.createElement('button');
      btnAll.className = 'btn btn-sm';
      btnAll.type = 'button';
      btnAll.textContent = 'Copiar tudo';
      btnAll.addEventListener('click', () => flashCopyButton(btnAll, fullLine));

      actions.appendChild(btnNum);
      actions.appendChild(btnAll);

      row.appendChild(cardEl);
      row.appendChild(actions);
      list.appendChild(row);
    }

    if (cards.length > 1) {
      bar.classList.remove('is-hidden');
      countEl.textContent = cards.length + ' cartões gerados';
      copyAllBtn.dataset.payload = allLines.join('\n');
    } else {
      bar.classList.add('is-hidden');
      copyAllBtn.dataset.payload = '';
    }
  }

  // --- Tool generation actions ---
  function runCpf() {
    const qty = clampQty('cpf-qty');
    const masked = segState['cpf-mask'] === '1';
    const uf = $('cpf-uf').value;
    const items = [];
    for (let i = 0; i < qty; i++) {
      const val = generateCpf(masked, uf);
      items.push({ value: val, copyText: val });
    }
    renderSimpleResults('cpf-list', 'cpf-all-bar', 'cpf-count', 'cpf-copy-all', items);
  }

  function runCnpj() {
    const qty = clampQty('cnpj-qty');
    const alpha = segState['cnpj-mode'] === 'alpha';
    const masked = segState['cnpj-mask'] === '1';
    const items = [];
    for (let i = 0; i < qty; i++) {
      const val = generateCnpj(masked, alpha);
      items.push({ value: val, copyText: val });
    }
    renderSimpleResults('cnpj-list', 'cnpj-all-bar', 'cnpj-count', 'cnpj-copy-all', items);
  }

  function runPlaca() {
    const qty = clampQty('placa-qty');
    const mode = segState['placa-mode'];
    const withHyphen = $('placa-hyphen').checked;
    const items = [];
    for (let i = 0; i < qty; i++) {
      const p = generatePlaca(mode, withHyphen);
      items.push({
        value: p.value,
        extra: p.mercosul ? '→ ' + p.mercosul + ' (Mercosul)' : '',
        copyText: p.value
      });
    }
    renderSimpleResults('placa-list', 'placa-all-bar', 'placa-count', 'placa-copy-all', items);
  }

  function runCns() {
    const qty = clampQty('cns-qty');
    const type = segState['cns-type'];
    const withSpaces = segState['cns-space'] === '1';
    const items = [];
    for (let i = 0; i < qty; i++) {
      const val = generateCns(type, withSpaces);
      items.push({ value: val, copyText: val });
    }
    renderSimpleResults('cns-list', 'cns-all-bar', 'cns-count', 'cns-copy-all', items);
  }

  function runCartao() {
    const qty = clampQty('cc-qty');
    const brand = segState['cc-brand'];
    const cards = [];
    for (let i = 0; i < qty; i++) {
      cards.push(generateCard(brand));
    }
    renderCardResults(cards);
  }

  // --- Validators binding ---
  function setValStatus(statusEl, state, label) {
    statusEl.classList.remove('is-valid', 'is-invalid');
    if (state === 'valid') {
      statusEl.classList.add('is-valid');
      statusEl.textContent = label || 'Válido';
    } else if (state === 'invalid') {
      statusEl.classList.add('is-invalid');
      statusEl.textContent = label || 'Inválido';
    } else {
      statusEl.textContent = '';
    }
  }

  function bindValidator(inputId, statusId, checkFn) {
    const input = $(inputId);
    const status = $(statusId);
    input.addEventListener('input', () => {
      const val = input.value;
      if (!val.trim()) {
        setValStatus(status, 'empty', '');
        return;
      }
      const res = checkFn(val);
      if (typeof res === 'boolean') {
        setValStatus(status, res ? 'valid' : 'invalid', res ? 'Válido' : 'Inválido');
      } else {
        setValStatus(status, res.valid ? 'valid' : 'invalid', res.label);
      }
    });
  }

  // --- Character counter UI ---
  function updateCounter() {
    const stats = analyzeText($('cnt-text').value);
    $('cnt-chars').textContent = String(stats.chars);
    $('cnt-nospaces').textContent = String(stats.noSpaces);
    $('cnt-words').textContent = String(stats.words);
    $('cnt-lines').textContent = String(stats.lines);
    $('cnt-paragraphs').textContent = String(stats.paragraphs);
    $('cnt-bytes').textContent = String(stats.bytes);
    $('cnt-reading').textContent = stats.reading;
  }

  function pasteInto(textareaEl, afterFn) {
    if (!navigator.clipboard || !navigator.clipboard.readText) return;
    navigator.clipboard.readText().then((text) => {
      if (typeof text !== 'string') return;
      textareaEl.value = text;
      if (afterFn) afterFn();
    }, () => {});
  }

  // --- Diff UI rendering ---
  function formatDiffSummary(diff) {
    if (diff.removed === 0 && diff.added === 0 && diff.altered === 0) {
      return { equal: true, text: 'Os textos são iguais' };
    }
    const parts = [];
    if (diff.removed > 0) {
      parts.push(diff.removed + (diff.removed === 1 ? ' linha removida' : ' linhas removidas'));
    }
    if (diff.added > 0) {
      parts.push(diff.added + (diff.added === 1 ? ' adicionada' : ' adicionadas'));
    }
    if (diff.altered > 0) {
      parts.push(diff.altered + (diff.altered === 1 ? ' alterada' : ' alteradas'));
    }
    return { equal: false, text: parts.join(' · ') };
  }

  function makeCell(cls, content) {
    const td = document.createElement('td');
    td.className = cls;
    if (content instanceof Node) td.appendChild(content);
    else td.textContent = content !== undefined && content !== null ? String(content) : '';
    return td;
  }

  function renderDiff() {
    if (!lastDiff) return;
    const section = document.querySelector('.tool-diff');
    const wrap = $('diff-result-wrap');
    const warn = $('diff-warn');
    const summaryEl = $('diff-summary');
    const outputEl = $('diff-output');

    section.classList.add('has-result');
    wrap.classList.remove('is-hidden');
    warn.classList.toggle('is-hidden', !lastDiff.tooLarge);

    const summary = formatDiffSummary(lastDiff);
    summaryEl.textContent = summary.text;
    summaryEl.classList.toggle('is-equal', summary.equal);

    outputEl.textContent = '';
    const table = document.createElement('table');
    table.className = 'diff-table';
    const tbody = document.createElement('tbody');
    const view = segState['diff-view'];
    const useWordDiff = !lastDiff.tooLarge;

    if (view === 'side') {
      for (let i = 0; i < lastDiff.rows.length; i++) {
        const r = lastDiff.rows[i];
        const tr = document.createElement('tr');
        tr.className = 'diff-row';

        if (r.kind === 'eq') {
          tr.appendChild(makeCell('diff-ln', r.lNum));
          tr.appendChild(makeCell('diff-mk', ''));
          tr.appendChild(makeCell('diff-txt', r.lText));
          tr.appendChild(makeCell('diff-ln diff-side-sep', r.rNum));
          tr.appendChild(makeCell('diff-mk', ''));
          tr.appendChild(makeCell('diff-txt', r.rText));
        } else if (r.kind === 'del') {
          tr.appendChild(makeCell('diff-ln diff-del', r.lNum));
          tr.appendChild(makeCell('diff-mk diff-del', '−'));
          tr.appendChild(makeCell('diff-txt diff-del', r.lText));
          tr.appendChild(makeCell('diff-ln diff-side-sep diff-empty', ''));
          tr.appendChild(makeCell('diff-mk diff-empty', ''));
          tr.appendChild(makeCell('diff-txt diff-empty', ''));
        } else if (r.kind === 'add') {
          tr.appendChild(makeCell('diff-ln diff-empty', ''));
          tr.appendChild(makeCell('diff-mk diff-empty', ''));
          tr.appendChild(makeCell('diff-txt diff-empty', ''));
          tr.appendChild(makeCell('diff-ln diff-side-sep diff-add', r.rNum));
          tr.appendChild(makeCell('diff-mk diff-add', '+'));
          tr.appendChild(makeCell('diff-txt diff-add', r.rText));
        } else {
          // Modified pair
          const leftContent = useWordDiff ? renderWordDiffFragment(r.lText, r.rText, 'left') : r.lText;
          const rightContent = useWordDiff ? renderWordDiffFragment(r.lText, r.rText, 'right') : r.rText;
          tr.appendChild(makeCell('diff-ln diff-del', r.lNum));
          tr.appendChild(makeCell('diff-mk diff-del', '−'));
          tr.appendChild(makeCell('diff-txt diff-del', leftContent));
          tr.appendChild(makeCell('diff-ln diff-side-sep diff-add', r.rNum));
          tr.appendChild(makeCell('diff-mk diff-add', '+'));
          tr.appendChild(makeCell('diff-txt diff-add', rightContent));
        }
        tbody.appendChild(tr);
      }
    } else {
      for (let i = 0; i < lastDiff.rows.length; i++) {
        const r = lastDiff.rows[i];
        if (r.kind === 'eq') {
          const tr = document.createElement('tr');
          tr.className = 'diff-row';
          tr.appendChild(makeCell('diff-ln', r.lNum));
          tr.appendChild(makeCell('diff-ln', r.rNum));
          tr.appendChild(makeCell('diff-mk', ''));
          tr.appendChild(makeCell('diff-txt', r.lText));
          tbody.appendChild(tr);
        } else if (r.kind === 'del') {
          const tr = document.createElement('tr');
          tr.className = 'diff-row diff-del';
          tr.appendChild(makeCell('diff-ln', r.lNum));
          tr.appendChild(makeCell('diff-ln', ''));
          tr.appendChild(makeCell('diff-mk', '−'));
          tr.appendChild(makeCell('diff-txt', r.lText));
          tbody.appendChild(tr);
        } else if (r.kind === 'add') {
          const tr = document.createElement('tr');
          tr.className = 'diff-row diff-add';
          tr.appendChild(makeCell('diff-ln', ''));
          tr.appendChild(makeCell('diff-ln', r.rNum));
          tr.appendChild(makeCell('diff-mk', '+'));
          tr.appendChild(makeCell('diff-txt', r.rText));
          tbody.appendChild(tr);
        } else {
          const trDel = document.createElement('tr');
          trDel.className = 'diff-row diff-del';
          trDel.appendChild(makeCell('diff-ln', r.lNum));
          trDel.appendChild(makeCell('diff-ln', ''));
          trDel.appendChild(makeCell('diff-mk', '−'));
          trDel.appendChild(makeCell('diff-txt', useWordDiff ? renderWordDiffFragment(r.lText, r.rText, 'left') : r.lText));
          tbody.appendChild(trDel);

          const trAdd = document.createElement('tr');
          trAdd.className = 'diff-row diff-add';
          trAdd.appendChild(makeCell('diff-ln', ''));
          trAdd.appendChild(makeCell('diff-ln', r.rNum));
          trAdd.appendChild(makeCell('diff-mk', '+'));
          trAdd.appendChild(makeCell('diff-txt', useWordDiff ? renderWordDiffFragment(r.lText, r.rText, 'right') : r.rText));
          tbody.appendChild(trAdd);
        }
      }
    }

    table.appendChild(tbody);
    outputEl.appendChild(table);
  }

  const DIFF_BASE_HEIGHT = 465;

  function updateDiffResetButton() {
    const section = document.querySelector('.tool-diff');
    const hasContent = $('diff-left').value.length > 0 || $('diff-right').value.length > 0;
    const hasResult = section.classList.contains('has-result');
    $('diff-reset').disabled = !(hasContent || hasResult);
  }

  function syncDiffHeights() {
    if (activeTool !== 'comparador') return;
    const section = document.querySelector('.tool-diff');
    if (section.classList.contains('has-result')) return;
    const panel = $('panel');
    const left = $('diff-left');
    const right = $('diff-right');
    const panelRect = panel.getBoundingClientRect();
    const leftRect = left.getBoundingClientRect();
    if (!panelRect.height || !leftRect.top) return;

    const padBottom = parseFloat(getComputedStyle(panel).paddingBottom) || 18;
    const maxH = Math.max(120, Math.floor(panelRect.bottom - padBottom - leftRect.top));
    const baseH = Math.min(DIFF_BASE_HEIGHT, maxH);

    const lScroll = left.scrollTop;
    const rScroll = right.scrollTop;
    left.style.height = baseH + 'px';
    right.style.height = baseH + 'px';

    // +2 accounts for top/bottom 1px borders under border-box sizing
    const needed = Math.max(baseH, left.scrollHeight + 2, right.scrollHeight + 2);
    const targetH = Math.min(maxH, needed);
    const overflow = needed > maxH ? 'auto' : 'hidden';

    left.style.height = targetH + 'px';
    right.style.height = targetH + 'px';
    left.style.overflowY = overflow;
    right.style.overflowY = overflow;
    left.scrollTop = lScroll;
    right.scrollTop = rScroll;
  }

  function runDiff() {
    const leftEl = $('diff-left');
    const rightEl = $('diff-right');
    const emptyWarn = $('diff-empty-warn');
    if (leftEl.value.length === 0 || rightEl.value.length === 0) {
      emptyWarn.classList.remove('is-hidden');
      syncDiffHeights();
      (leftEl.value.length === 0 ? leftEl : rightEl).focus();
      return;
    }
    emptyWarn.classList.add('is-hidden');
    const opts = {
      ignoreCase: $('diff-opt-case').checked,
      ignoreTrim: $('diff-opt-trim').checked,
      ignoreBlank: $('diff-opt-blank').checked
    };
    lastDiff = computeLineDiff(leftEl.value, rightEl.value, opts);
    renderDiff();
    updateDiffResetButton();
  }

  function resetDiff() {
    const section = document.querySelector('.tool-diff');
    $('diff-left').value = '';
    $('diff-right').value = '';
    lastDiff = null;
    section.classList.remove('has-result');
    $('diff-result-wrap').classList.add('is-hidden');
    $('diff-warn').classList.add('is-hidden');
    $('diff-empty-warn').classList.add('is-hidden');
    $('diff-output').textContent = '';
    $('diff-summary').textContent = '';
    syncDiffHeights();
    updateDiffResetButton();
    $('diff-left').focus();
  }

  function syncPlacaHyphenState() {
    const isAntiga = segState['placa-mode'] === 'antiga';
    $('placa-hyphen').disabled = !isAntiga;
    $('placa-hyphen-wrap').classList.toggle('is-disabled', !isAntiga);
  }

  function triggerPrimaryAction() {
    if (activeTool === 'cpf') runCpf();
    else if (activeTool === 'cnpj') runCnpj();
    else if (activeTool === 'placa') runPlaca();
    else if (activeTool === 'cns') runCns();
    else if (activeTool === 'cartao') runCartao();
    else if (activeTool === 'comparador') runDiff();
  }

  // --- Wire events ---
  $('close').addEventListener('click', () => window.devkit.close());
  // Maximizar / Restaurar (the button, or a double click on the top bar outside its buttons)
  function toggleMax() {
    if (!window.devkit.toggleMax) return;
    window.devkit.toggleMax().then((on) => {
      document.body.classList.toggle('is-max', on);
      const b = $('max');
      b.setAttribute('aria-label', on ? 'Restaurar' : 'Maximizar');
      b.title = on ? 'Restaurar' : 'Maximizar';
      syncDiffHeights();
    });
  }
  $('max').addEventListener('click', toggleMax);
  $('min').addEventListener('click', () => { if (window.devkit.minimize) window.devkit.minimize(); });
  document.querySelector('.top').addEventListener('dblclick', (e) => { if (!e.target.closest('button')) toggleMax(); });

  const nav = $('tools-nav');
  nav.addEventListener('click', (e) => {
    const btn = e.target.closest('.tool-btn');
    if (!btn) return;
    switchTool(btn.dataset.tool);
  });

  nav.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    const btns = Array.from(nav.querySelectorAll('.tool-btn'));
    const cur = btns.indexOf(document.activeElement);
    const idx = cur >= 0 ? cur : TOOL_ORDER.indexOf(activeTool);
    const next = (idx + (e.key === 'ArrowDown' ? 1 : -1) + btns.length) % btns.length;
    switchTool(btns[next].dataset.tool);
    btns[next].focus();
  });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      const active = document.activeElement;
      const isTextField = active && (
        active.tagName === 'TEXTAREA' ||
        (active.tagName === 'INPUT' && active.type !== 'checkbox' && active.type !== 'number' && active.type !== 'radio')
      );
      if (isTextField && active.value.length > 0) {
        e.preventDefault();
        active.blur();
        return;
      }
      e.preventDefault();
      window.devkit.close();
      return;
    }

    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
      e.preventDefault();
      triggerPrimaryAction();
    }
  });

  // Segmented controls
  document.addEventListener('click', (e) => {
    const btn = e.target.closest('.seg-btn');
    if (!btn) return;
    const group = btn.dataset.group;
    const value = btn.dataset.value;
    if (!group) return;

    segState[group] = value;
    const siblings = btn.parentElement.querySelectorAll('.seg-btn');
    for (let i = 0; i < siblings.length; i++) {
      siblings[i].classList.toggle('is-active', siblings[i] === btn);
    }

    if (group === 'cpf-mask') runCpf();
    else if (group === 'cnpj-mode' || group === 'cnpj-mask') runCnpj();
    else if (group === 'placa-mode') {
      syncPlacaHyphenState();
      runPlaca();
    }
    else if (group === 'cns-type' || group === 'cns-space') runCns();
    else if (group === 'cc-brand') runCartao();
    else if (group === 'diff-view' && lastDiff) renderDiff();
  });

  // Generator controls
  $('cpf-gen').addEventListener('click', runCpf);
  $('cpf-uf').addEventListener('change', runCpf);
  $('cnpj-gen').addEventListener('click', runCnpj);
  $('placa-gen').addEventListener('click', runPlaca);
  $('placa-hyphen').addEventListener('change', runPlaca);
  $('cns-gen').addEventListener('click', runCns);
  $('cc-gen').addEventListener('click', runCartao);

  ['cpf-copy-all', 'cnpj-copy-all', 'placa-copy-all', 'cns-copy-all', 'cc-copy-all'].forEach((id) => {
    const btn = $(id);
    btn.addEventListener('click', () => {
      if (btn.dataset.payload) flashCopyButton(btn, btn.dataset.payload);
    });
  });

  // Validators
  bindValidator('cpf-val', 'cpf-val-status', validateCpf);
  bindValidator('cnpj-val', 'cnpj-val-status', validateCnpj);
  bindValidator('placa-val', 'placa-val-status', (v) => {
    const res = validatePlaca(v);
    return { valid: res.valid, label: res.valid ? 'Válido · ' + res.kind : 'Inválido' };
  });
  bindValidator('cns-val', 'cns-val-status', validateCns);
  bindValidator('cc-val', 'cc-val-status', (v) => {
    const res = validateCard(v);
    return { valid: res.valid, label: res.valid ? 'Válido · ' + res.brand : 'Inválido' };
  });

  // Character counter
  $('cnt-text').addEventListener('input', updateCounter);
  $('cnt-clear').addEventListener('click', () => {
    $('cnt-text').value = '';
    updateCounter();
    $('cnt-text').focus();
  });
  $('cnt-paste').addEventListener('click', () => pasteInto($('cnt-text'), updateCounter));

  // Text diff
  function onDiffInput() {
    $('diff-empty-warn').classList.add('is-hidden');
    syncDiffHeights();
    updateDiffResetButton();
  }
  $('diff-run').addEventListener('click', runDiff);
  $('diff-reset').addEventListener('click', resetDiff);
  $('diff-left').addEventListener('input', onDiffInput);
  $('diff-right').addEventListener('input', onDiffInput);
  ['diff-opt-case', 'diff-opt-trim', 'diff-opt-blank'].forEach((id) => {
    $(id).addEventListener('change', () => {
      if (document.querySelector('.tool-diff').classList.contains('has-result')) {
        runDiff();
      }
    });
  });
  $('diff-paste-left').addEventListener('click', () => pasteInto($('diff-left'), onDiffInput));
  $('diff-paste-right').addEventListener('click', () => pasteInto($('diff-right'), onDiffInput));
  $('diff-clear-left').addEventListener('click', () => {
    $('diff-left').value = '';
    onDiffInput();
    $('diff-left').focus();
  });
  $('diff-clear-right').addEventListener('click', () => {
    $('diff-right').value = '';
    onDiffInput();
    $('diff-right').focus();
  });
  window.addEventListener('resize', syncDiffHeights);

  // Initial state: 1 generated value in each generator, opens on CPF
  syncPlacaHyphenState();
  runCpf();
  runCnpj();
  runPlaca();
  runCns();
  runCartao();
  updateCounter();
  const requestedTool = new URLSearchParams(location.search).get('tool');
  if (requestedTool && TOOL_ORDER.indexOf(requestedTool) !== -1) {
    document.body.classList.add('single-tool');
    switchTool(requestedTool);
  } else {
    switchTool('cpf');
  }
  updateDiffResetButton();
  window.devkitSwitchTool = switchTool;
  }

  // --- Self-test (only runs when called explicitly) ---
  function devkitSelfTest() {
    const N = 200;
    const ufs = ['', 'SP', 'RJ', 'MG', 'RS', 'DF', 'BA', 'AM', 'CE', 'PE', 'PR'];
    const brands = Object.keys(CARD_BRANDS);
    const checks = [
      {
        name: 'CPF',
        run: (i) => validateCpf(generateCpf(i % 2 === 0, ufs[i % ufs.length]))
      },
      {
        name: 'CNPJ Numérico',
        run: (i) => validateCnpj(generateCnpj(i % 2 === 0, false))
      },
      {
        name: 'CNPJ Alfanumérico',
        run: (i) => validateCnpj(generateCnpj(i % 2 === 0, true))
      },
      {
        name: 'Placa Mercosul',
        run: () => validatePlaca(generatePlaca('mercosul', false).value).valid
      },
      {
        name: 'Placa Antiga',
        run: (i) => {
          const p = generatePlaca('antiga', i % 2 === 0);
          return validatePlaca(p.value).valid && validatePlaca(p.mercosul).valid;
        }
      },
      {
        name: 'CNS Definitivo',
        run: (i) => validateCns(generateCns('def', i % 2 === 0))
      },
      {
        name: 'CNS Provisório',
        run: (i) => validateCns(generateCns('prov', i % 2 === 0))
      },
      {
        name: 'Cartão de Crédito',
        run: (i) => validateCard(generateCard(brands[i % brands.length]).formatted).valid
      }
    ];

    let totalPass = 0;
    let totalCount = 0;
    const summary = {};
    for (let c = 0; c < checks.length; c++) {
      let passed = 0;
      for (let i = 0; i < N; i++) {
        if (checks[c].run(i)) passed++;
      }
      totalPass += passed;
      totalCount += N;
      summary[checks[c].name] = passed + '/' + N;
      console.log('[devkitSelfTest] ' + checks[c].name + ': ' + passed + '/' + N);
    }

    const knownValid =
      validateCpf('529.982.247-25') &&
      validateCnpj('11.222.333/0001-81') &&
      validateCard('4111 1111 1111 1111').valid;
    console.log('[devkitSelfTest] Exemplos conhecidos: ' + (knownValid ? 'OK' : 'FALHA'));
    console.log('[devkitSelfTest] Total: ' + totalPass + '/' + totalCount);
    return { totalPass, totalCount, knownValid, summary };
  }

  window.devkitSelfTest = devkitSelfTest;
})();
