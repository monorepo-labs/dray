/// The reader's account picture: a made-up person, drawn here.
const PERSON = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">
<rect width="96" height="96" fill="#e9b872"/>
<path d="M22 44C20 20 36 10 50 11c17 1 27 14 25 33 0 10 3 16 1 24H22c-3-8 0-15 0-24Z" fill="#3b2620"/>
<path d="M10 100c2-20 17-27 38-27s36 7 38 27Z" fill="#2f6f73"/>
<path d="M39 60h18v14c0 6-4 9-9 9s-9-3-9-9Z" fill="#b9764f"/>
<path d="M30 43c0-13 7-20 18-20s18 7 18 20c0 14-8 24-18 24S30 57 30 43Z" fill="#d08f66"/>
<path d="M28 43c0-15 9-24 22-23 11 1 18 9 18 22-9-1-17-5-21-12-3 7-9 11-19 13Z" fill="#3b2620"/>
<circle cx="41" cy="46" r="2.3" fill="#2a1a16"/><circle cx="55" cy="46" r="2.3" fill="#2a1a16"/>
<path d="M42 56c3 4 9 4 12 0" fill="none" stroke="#2a1a16" stroke-width="2.4" stroke-linecap="round"/>
</svg>`;

export const ME = { name: "Maya", picture: `data:image/svg+xml,${encodeURIComponent(PERSON)}` };
