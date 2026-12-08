export interface SpotlightEvalResult {
  kind: "math" | "currency" | "unit";
  title: string;
  subtitle: string;
  copyValue: string;
}

// Reference exchange rates relative to 1 USD for instant offline conversion
const USD_RATES: Record<string, { rate: number; label: string }> = {
  usd: { rate: 1, label: "USD" },
  inr: { rate: 84.7, label: "INR" },
  eur: { rate: 0.95, label: "EUR" },
  gbp: { rate: 0.79, label: "GBP" },
  jpy: { rate: 151.5, label: "JPY" },
  aud: { rate: 1.56, label: "AUD" },
  cad: { rate: 1.41, label: "CAD" },
  sgd: { rate: 1.34, label: "SGD" },
  aed: { rate: 3.67, label: "AED" },
  chf: { rate: 0.88, label: "CHF" },
  cny: { rate: 7.26, label: "CNY" },
};

const LENGTH_TO_METERS: Record<string, { factor: number; label: string }> = {
  m: { factor: 1, label: "m" },
  meter: { factor: 1, label: "m" },
  meters: { factor: 1, label: "m" },
  km: { factor: 1000, label: "km" },
  cm: { factor: 0.01, label: "cm" },
  mm: { factor: 0.001, label: "mm" },
  mi: { factor: 1609.344, label: "mi" },
  mile: { factor: 1609.344, label: "mi" },
  miles: { factor: 1609.344, label: "mi" },
  yd: { factor: 0.9144, label: "yd" },
  ft: { factor: 0.3048, label: "ft" },
  feet: { factor: 0.3048, label: "ft" },
  foot: { factor: 0.3048, label: "ft" },
  in: { factor: 0.0254, label: "in" },
  inch: { factor: 0.0254, label: "in" },
  inches: { factor: 0.0254, label: "in" },
};

const WEIGHT_TO_KG: Record<string, { factor: number; label: string }> = {
  kg: { factor: 1, label: "kg" },
  g: { factor: 0.001, label: "g" },
  mg: { factor: 0.000001, label: "mg" },
  lb: { factor: 0.45359237, label: "lb" },
  lbs: { factor: 0.45359237, label: "lb" },
  oz: { factor: 0.0283495, label: "oz" },
};

const DATA_TO_BYTES: Record<string, { factor: number; label: string }> = {
  b: { factor: 1, label: "B" },
  kb: { factor: 1024, label: "KB" },
  mb: { factor: 1024 ** 2, label: "MB" },
  gb: { factor: 1024 ** 3, label: "GB" },
  tb: { factor: 1024 ** 4, label: "TB" },
};

function formatNumber(n: number): string {
  if (!Number.isFinite(n)) return "";
  if (Math.abs(n - Math.round(n)) < 1e-9) {
    return Math.round(n).toLocaleString("en-US");
  }
  return Number(n.toFixed(4)).toLocaleString("en-US", {
    maximumFractionDigits: 4,
  });
}

function tryConvertCurrency(raw: string): SpotlightEvalResult | null {
  const m = raw.match(
    /^\s*([\d,]+(?:\.\d+)?)\s*([a-zA-Z]{3})\s+(?:to|in)\s+([a-zA-Z]{3})\s*$/i,
  );
  if (!m) return null;

  const amount = Number(m[1].replace(/,/g, ""));
  const fromKey = m[2].toLowerCase();
  const toKey = m[3].toLowerCase();
  const from = USD_RATES[fromKey];
  const to = USD_RATES[toKey];
  if (!from || !to || !Number.isFinite(amount)) return null;

  const converted = (amount / from.rate) * to.rate;
  const formatted = converted.toLocaleString("en-US", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });

  return {
    kind: "currency",
    title: `${formatted} ${to.label}`,
    subtitle: `${amount.toLocaleString("en-US")} ${from.label} = ${formatted} ${to.label} (Reference Rate)`,
    copyValue: `${formatted} ${to.label}`,
  };
}

function tryConvertUnit(raw: string): SpotlightEvalResult | null {
  const m = raw.match(
    /^\s*(-?[\d,]+(?:\.\d+)?)\s*°?([a-zA-Z]+)\s+(?:to|in)\s+°?([a-zA-Z]+)\s*$/i,
  );
  if (!m) return null;

  const value = Number(m[1].replace(/,/g, ""));
  const fromUnit = m[2].toLowerCase();
  const toUnit = m[3].toLowerCase();
  if (!Number.isFinite(value)) return null;

  // Temperature
  const tempAliases: Record<string, "c" | "f" | "k"> = {
    c: "c",
    celsius: "c",
    f: "f",
    fahrenheit: "f",
    k: "k",
    kelvin: "k",
  };
  const tf = tempAliases[fromUnit];
  const tt = tempAliases[toUnit];
  if (tf && tt) {
    let celsius = value;
    if (tf === "f") celsius = (value - 32) * (5 / 9);
    if (tf === "k") celsius = value - 273.15;

    let out = celsius;
    if (tt === "f") out = celsius * (9 / 5) + 32;
    if (tt === "k") out = celsius + 273.15;

    const unitLabel = tt === "k" ? "K" : `°${tt.toUpperCase()}`;
    const formatted = formatNumber(out);
    return {
      kind: "unit",
      title: `${formatted} ${unitLabel}`,
      subtitle: `${formatNumber(value)} ${tf === "k" ? "K" : `°${tf.toUpperCase()}`} = ${formatted} ${unitLabel}`,
      copyValue: `${formatted} ${unitLabel}`,
    };
  }

  // Length, Weight, Data
  for (const table of [LENGTH_TO_METERS, WEIGHT_TO_KG, DATA_TO_BYTES]) {
    const f = table[fromUnit];
    const t = table[toUnit];
    if (f && t) {
      const converted = (value * f.factor) / t.factor;
      const formatted = formatNumber(converted);
      return {
        kind: "unit",
        title: `${formatted} ${t.label}`,
        subtitle: `${formatNumber(value)} ${f.label} = ${formatted} ${t.label}`,
        copyValue: `${formatted} ${t.label}`,
      };
    }
  }

  return null;
}

// Pure recursive-descent arithmetic evaluator (no eval)
function evaluateMathExpression(expr: string): number | null {
  const cleaned = expr.trim().replace(/,/g, "");
  if (!cleaned || !/^[0-9+\-*/%^().\s a-zA-Z]+$/.test(cleaned)) {
    return null;
  }

  // Require at least one operator or function call so plain numbers don't trigger math banner
  if (!/[+\-*/%^()]/.test(cleaned) && !/\b(sqrt|abs|sin|cos|tan)\b/i.test(cleaned)) {
    return null;
  }

  // Percentage shortcut: "15% of 240"
  const pctMatch = cleaned.match(/^(\d+(?:\.\d+)?)\s*%\s*of\s*(\d+(?:\.\d+)?)$/i);
  if (pctMatch) {
    return (Number(pctMatch[1]) / 100) * Number(pctMatch[2]);
  }

  type Token =
    | { type: "num"; value: number }
    | { type: "op"; value: string }
    | { type: "ident"; value: string }
    | { type: "paren"; value: "(" | ")" };

  const tokens: Token[] = [];
  let i = 0;
  while (i < cleaned.length) {
    const ch = cleaned[i];
    if (ch === " ") {
      i++;
      continue;
    }
    if (/[0-9.]/.test(ch)) {
      let end = i;
      while (end < cleaned.length && /[0-9.]/.test(cleaned[end])) end++;
      const val = Number(cleaned.slice(i, end));
      if (!Number.isFinite(val)) return null;
      tokens.push({ type: "num", value: val });
      i = end;
      continue;
    }
    if (/[a-zA-Z]/.test(ch)) {
      let end = i;
      while (end < cleaned.length && /[a-zA-Z]/.test(cleaned[end])) end++;
      const ident = cleaned.slice(i, end).toLowerCase();
      if (ident === "pi") {
        tokens.push({ type: "num", value: Math.PI });
      } else if (ident === "e") {
        tokens.push({ type: "num", value: Math.E });
      } else {
        tokens.push({ type: "ident", value: ident });
      }
      i = end;
      continue;
    }
    if (ch === "(" || ch === ")") {
      tokens.push({ type: "paren", value: ch });
      i++;
      continue;
    }
    if ("+-*/%^".includes(ch)) {
      tokens.push({ type: "op", value: ch });
      i++;
      continue;
    }
    return null;
  }

  let pos = 0;
  const peek = () => tokens[pos];
  const consume = () => tokens[pos++];

  function parseExpr(): number | null {
    let left = parseTerm();
    if (left === null) return null;
    while (peek()?.type === "op" && (peek()?.value === "+" || peek()?.value === "-")) {
      const op = consume().value;
      const right = parseTerm();
      if (right === null) return null;
      left = op === "+" ? left + right : left - right;
    }
    return left;
  }

  function parseTerm(): number | null {
    let left = parsePower();
    if (left === null) return null;
    while (
      peek()?.type === "op" &&
      (peek()?.value === "*" || peek()?.value === "/" || peek()?.value === "%")
    ) {
      const op = consume().value;
      const right = parsePower();
      if (right === null) return null;
      if (op === "*") left *= right;
      else if (op === "/") {
        if (right === 0) return null;
        left /= right;
      } else {
        if (right === 0) return null;
        left %= right;
      }
    }
    return left;
  }

  function parsePower(): number | null {
    const base = parseUnary();
    if (base === null) return null;
    if (peek()?.type === "op" && peek()?.value === "^") {
      consume();
      const exp = parsePower();
      if (exp === null) return null;
      return Math.pow(base, exp);
    }
    return base;
  }

  function parseUnary(): number | null {
    if (peek()?.type === "op" && (peek()?.value === "-" || peek()?.value === "+")) {
      const op = consume().value;
      const val = parseUnary();
      if (val === null) return null;
      return op === "-" ? -val : val;
    }
    return parsePrimary();
  }

  function parsePrimary(): number | null {
    const tok = peek();
    if (!tok) return null;
    if (tok.type === "num") {
      consume();
      return tok.value;
    }
    if (tok.type === "ident") {
      const fnName = consume().value;
      if (peek()?.type !== "paren" || peek()?.value !== "(") return null;
      consume();
      const arg = parseExpr();
      if (arg === null || peek()?.type !== "paren" || peek()?.value !== ")") return null;
      consume();
      if (fnName === "sqrt") return arg >= 0 ? Math.sqrt(arg) : null;
      if (fnName === "abs") return Math.abs(arg);
      if (fnName === "sin") return Math.sin(arg);
      if (fnName === "cos") return Math.cos(arg);
      if (fnName === "tan") return Math.tan(arg);
      return null;
    }
    if (tok.type === "paren" && tok.value === "(") {
      consume();
      const inner = parseExpr();
      if (inner === null || peek()?.type !== "paren" || peek()?.value !== ")") return null;
      consume();
      return inner;
    }
    return null;
  }

  const result = parseExpr();
  if (result === null || pos !== tokens.length || !Number.isFinite(result)) {
    return null;
  }
  return result;
}

export function evaluateSpotlightQuery(query: string): SpotlightEvalResult | null {
  const trimmed = query.trim();
  if (!trimmed) return null;

  const currency = tryConvertCurrency(trimmed);
  if (currency) return currency;

  const unit = tryConvertUnit(trimmed);
  if (unit) return unit;

  const mathVal = evaluateMathExpression(trimmed);
  if (mathVal !== null) {
    const formatted = formatNumber(mathVal);
    return {
      kind: "math",
      title: `= ${formatted}`,
      subtitle: `${trimmed} = ${formatted}`,
      copyValue: formatted,
    };
  }

  return null;
}
