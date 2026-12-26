/// Drawn stand-ins for photos and screenshots, so no frame ships a picture file.
const svg = (w: number, h: number, body: string) =>
  `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" font-family="-apple-system,Helvetica,Arial,sans-serif">${body}</svg>`)}`;

const row = (y: number, hue: string, name: string, price: string) => `
  <rect x="24" y="${y}" width="72" height="72" rx="14" fill="${hue}"/>
  <path d="M${44} ${y + 48}l14-20 12 14 6-6 10 12z" fill="#fff" opacity=".7"/>
  <text x="114" y="${y + 32}" font-size="19" font-weight="600" fill="#1b1f1d">${name}</text>
  <text x="114" y="${y + 56}" font-size="16" fill="#7a827e">Qty 1</text>
  <text x="366" y="${y + 32}" font-size="18" text-anchor="end" fill="#1b1f1d">${price}</text>`;

/// The bug: the total runs under the button and off the screen.
export const checkout = svg(390, 844, `
  <rect width="390" height="844" fill="#f7f5f0"/>
  <text x="24" y="60" font-size="17" font-weight="600" fill="#1b1f1d">9:41</text>
  <text x="195" y="122" font-size="22" font-weight="700" text-anchor="middle" fill="#1b1f1d">Checkout</text>
  ${row(170, "#e2a26b", "Clay mug", "$24.00")}${row(262, "#7fa08a", "Linen throw", "$86.00")}${row(354, "#c97b63", "Desk lamp", "$140.00")}
  <path d="M24 456h342" stroke="#ddd8cc" stroke-width="2"/>
  <text x="24" y="500" font-size="19" fill="#1b1f1d">Shipping</text><text x="366" y="500" font-size="19" text-anchor="end" fill="#1b1f1d">$8.00</text>
  <rect x="0" y="540" width="390" height="150" fill="#fff"/>
  <text x="24" y="622" font-size="26" font-weight="700" fill="#1b1f1d">Total</text>
  <text x="196" y="622" font-size="34" font-weight="700" fill="#1b1f1d">$1,258.00</text>
  <rect x="236" y="572" width="180" height="84" rx="20" fill="#1f5c43"/>
  <text x="262" y="622" font-size="22" font-weight="700" fill="#fff">Pay now</text>`);

export const cart = svg(390, 844, `
  <rect width="390" height="844" fill="#2c5a47"/>
  <text x="24" y="60" font-size="17" font-weight="600" fill="#fff">9:41</text>
  <text x="24" y="136" font-size="34" font-weight="700" fill="#fff">Your cart</text>
  <rect x="24" y="180" width="342" height="230" rx="24" fill="#e2a26b"/>
  <circle cx="150" cy="300" r="62" fill="#f7e6cf"/><path d="M212 268h30a32 32 0 010 64h-30" stroke="#f7e6cf" stroke-width="16" fill="none"/>
  <text x="24" y="456" font-size="22" font-weight="600" fill="#fff">Clay mug, large</text>
  <text x="24" y="486" font-size="18" fill="#c4d8cc">Ships Tuesday</text>
  <rect x="24" y="530" width="230" height="76" rx="20" fill="#d9f27e"/><text x="54" y="577" font-size="22" font-weight="700" fill="#14201b">Pay now</text>
  <text x="226" y="582" font-size="38" font-weight="700" fill="#fff">$1,258.00</text>`);

/// A photo of the whiteboard.
export const sketch = svg(1200, 900, `
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#f1eee7"/><stop offset="1" stop-color="#cfcac0"/></linearGradient></defs>
  <rect width="1200" height="900" fill="url(#g)"/>
  <g fill="none" stroke-linecap="round" stroke-linejoin="round" stroke-width="13" transform="rotate(-3 600 450)">
    <path d="M428 96q170-10 344 2q14 340 2 690q-170 14-346 0q-14-350 0-692z" stroke="#25324a"/>
    <path d="M476 190h246M476 262h180M476 334h214" stroke="#25324a" opacity=".55"/>
    <path d="M476 470h90M640 466q46-12 84 4" stroke="#c2402f"/>
    <path d="M474 566q126-10 252 0q8 54 0 112q-126 10-252 0q-8-54 0-112z" stroke="#1d6b4c"/>
    <path d="M556 622h92" stroke="#1d6b4c"/>
    <path d="M900 470q-60-20-104 0M826 440l-32 30 36 26" stroke="#c2402f"/>
    <path d="M940 440l0 60M924 456h40M1000 440v60M1000 440q46 10 0 32" stroke="#c2402f"/>
  </g>`);

export const recording = svg(390, 844, `
  <rect width="390" height="844" fill="#dfe8df"/><rect y="250" width="390" height="594" rx="34" fill="#fff"/>
  <circle cx="195" cy="150" r="54" fill="#1f5c43"/><path d="M170 150l18 18 34-36" stroke="#fff" stroke-width="10" fill="none"/>
  <text x="195" y="330" font-size="28" font-weight="700" text-anchor="middle" fill="#1b1f1d">Order placed</text>
  <rect x="40" y="372" width="310" height="64" rx="16" fill="#eef2ee"/><rect x="40" y="452" width="310" height="64" rx="16" fill="#eef2ee"/><rect x="40" y="532" width="200" height="64" rx="16" fill="#eef2ee"/>`);

type Sky = [string, string, string, string];
const hills = ([a, b, c, d]: Sky, sun = 300) => svg(600, 600, `
  <defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs>
  <rect width="600" height="600" fill="url(#s)"/><circle cx="${sun}" cy="230" r="46" fill="#fff" opacity=".85"/>
  <path d="M0 390l120-110 90 70 130-150 120 130 140-80v350H0z" fill="${c}"/><path d="M0 480q150-90 300-20t300-40v180H0z" fill="${d}"/>`);
const plant = (bg: string, leaf: string) => svg(600, 600, `
  <rect width="600" height="600" fill="${bg}"/><path d="M220 420h160l-22 130H242z" fill="#b8694a"/>
  <g fill="${leaf}"><path d="M300 420Q180 330 170 170Q300 220 300 420"/><path d="M300 420Q420 330 440 150Q310 210 300 420"/><path d="M300 420Q240 250 306 90Q370 250 300 420"/></g>`);
const coffee = svg(600, 600, `
  <rect width="600" height="600" fill="#8c6a4f"/><path d="M0 120h600M0 300h600M0 480h600" stroke="#7a5a41" stroke-width="6"/>
  <circle cx="310" cy="300" r="180" fill="#f4efe6"/><circle cx="310" cy="300" r="130" fill="#fff"/><circle cx="310" cy="300" r="112" fill="#5b3a26"/><path d="M310 240q50-40 70 10q-10 50-70 100q-60-50-70-100q20-50 70-10z" fill="#d8b48c"/>`);
const receipt = svg(600, 600, `
  <rect width="600" height="600" fill="#3c4148"/><g transform="rotate(5 300 300)"><rect x="170" y="40" width="260" height="560" fill="#f8f6f1"/>
  <path d="M200 100h200M200 150h130M200 190h160M200 230h110M200 270h150M200 340h200" stroke="#555" stroke-width="9"/><path d="M200 400h80M340 400h60" stroke="#111" stroke-width="16"/></g>`);

/// The rest of the camera roll, behind the picker.
export const ROLL = [
  hills(["#22344f", "#e79a6d", "#3b3f5c", "#1c2233"]),
  coffee,
  plant("#e9e2d3", "#3f6b4d"),
  hills(["#9cc6e6", "#e8f1f2", "#6f8f9d", "#3d6b57"], 420),
  receipt,
  hills(["#432f5e", "#f0a3a0", "#5b3f6b", "#2a1d3a"], 180),
  plant("#cbd8d2", "#2f5d52"),
  hills(["#f3c98b", "#f9ecd2", "#c98d5c", "#7a4e35"], 460),
];
