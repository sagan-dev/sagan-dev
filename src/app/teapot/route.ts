// HTTP 418 easter egg, like google.com/teapot. A route handler is used because pages cannot set a custom status.
export const dynamic = "force-static";

const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>418 I'm a teapot</title>
<meta name="description" content="HTTP 418 I'm a teapot (RFC 2324).">
<style>
:root{color-scheme:light dark;--bg:#fbf7f0;--fg:#2b2118;--muted:#5b4d40;--body:#c8553d;--lid:#a8402c;--tea:#b5651d;--link:#8a2f1c}
@media (prefers-color-scheme:dark){:root{--bg:#1b1511;--fg:#f4ece2;--muted:#c9bcae;--body:#d9694f;--lid:#b8503a;--tea:#e0a458;--link:#ffb59f}}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:24px;background:var(--bg);color:var(--fg);font:16px/1.5 system-ui,-apple-system,"Segoe UI",sans-serif;text-align:center}
h1{font-size:clamp(1.8rem,6vw,2.8rem);margin:.2em 0 .3em}
h1 span{color:var(--body)}
p{margin:.4em auto;max-width:34em;color:var(--muted)}
blockquote{margin:.8em auto;max-width:30em;font-style:italic;color:var(--fg)}
button{all:unset;cursor:pointer;display:block;margin:0 auto;border-radius:16px;padding:8px}
button:focus-visible{outline:3px solid var(--link);outline-offset:2px}
svg{width:min(80vw,340px);height:auto;overflow:visible}
#pot{transform-origin:50% 85%;transition:transform .9s ease}
.tilt #pot{transform:rotate(-24deg)}
#stream{stroke:var(--tea);stroke-width:5;stroke-linecap:round;fill:none;stroke-dasharray:90;stroke-dashoffset:90;opacity:0;transition:stroke-dashoffset .6s ease .5s,opacity .2s ease .5s}
.tilt #stream{stroke-dashoffset:0;opacity:1}
#cupTea{fill:var(--tea);transform-origin:50% 100%;transform:scaleY(0);transition:transform 1.6s ease 1s}
.tilt #cupTea{transform:scaleY(1)}
.steam{stroke:var(--muted);stroke-width:3;stroke-linecap:round;fill:none;opacity:.5}
.app{display:inline-block;margin-top:1.2em;padding:.7em 1.2em;border:2px solid var(--link);border-radius:999px;color:var(--link);font-weight:600;text-decoration:none}
.app:hover,.app:focus-visible{background:var(--link);color:var(--bg)}
small{display:block;margin-top:1.5em;color:var(--muted)}
@media (prefers-reduced-motion:reduce){#pot,#stream,#cupTea{transition:none}}
</style>
</head>
<body>
<main>
<button id="b" type="button" aria-pressed="false" aria-label="Teapot. Activate to tip it over and pour tea.">
<svg viewBox="0 0 340 260" role="img" aria-labelledby="t d">
<title id="t">A red teapot</title>
<desc id="d">A short, stout teapot beside a cup. When tipped, tea pours from the spout into the cup.</desc>
<path class="steam" d="M110 50c-8-10 8-18 0-30M135 50c-8-10 8-18 0-30"/>
<g id="pot">
<path d="M215 120c40-10 55 30 20 55" fill="none" stroke="var(--body)" stroke-width="12" stroke-linecap="round"/>
<path d="M60 105c-18-6-30-22-34-40 14 4 26 12 36 24z" fill="var(--body)"/>
<path d="M50 110c0 60 30 110 90 110h30c55 0 70-50 60-110z" fill="var(--body)"/>
<path d="M65 110h185v10H65z" fill="var(--lid)"/>
<path d="M90 110c0-30 20-40 68-40s68 10 68 40z" fill="var(--lid)"/>
<circle cx="158" cy="62" r="10" fill="var(--lid)"/>
</g>
<path id="stream" d="M30 70C10 80 6 130 6 170"/>
<path d="M270 190h60l-8 55h-44z" fill="none" stroke="var(--fg)" stroke-width="5" stroke-linejoin="round"/>
<clipPath id="c"><path d="M274 192h52l-7 51h-38z"/></clipPath>
<rect id="cupTea" x="270" y="192" width="60" height="55" clip-path="url(#c)"/>
</svg>
</button>
<h1><span>418.</span> I'm a teapot</h1>
<blockquote>&ldquo;The requested entity body is short and stout. Tip me over and pour me out.&rdquo;</blockquote>
<p>Tap the teapot to tip it over. See <a href="https://www.rfc-editor.org/rfc/rfc2324" style="color:var(--link)">RFC 2324</a>, the Hyper Text Coffee Pot Control Protocol.</p>
<a class="app" href="/apps/teapot">418 Teapot &mdash; HTTP Client for Mac and iPad</a>
</main>
<script>
(function(){
var b=document.getElementById("b"),on=false,mq=window.matchMedia("(prefers-reduced-motion: reduce)");
function set(v){on=v;document.body.classList.toggle("tilt",v);b.setAttribute("aria-pressed",v)}
b.addEventListener("click",function(){set(!on)});
function orient(e){if(e.gamma==null)return;var g=Math.abs(e.gamma);if(g>35&&!on)set(true);else if(g<12&&on)set(false)}
function listen(){window.addEventListener("deviceorientation",orient)}
try{
if(typeof DeviceOrientationEvent!=="undefined"&&!mq.matches){
if(typeof DeviceOrientationEvent.requestPermission==="function"){
b.addEventListener("click",function once(){b.removeEventListener("click",once);
DeviceOrientationEvent.requestPermission().then(function(s){if(s==="granted")listen()}).catch(function(){})});
}else listen();
}}catch(e){}
})();
</script>
</body>
</html>`;

const headers = {
  "Content-Type": "text/html; charset=utf-8",
  "Cache-Control": "public, max-age=300",
};

export function GET() {
  return new Response(html, { status: 418, headers });
}

export function HEAD() {
  return new Response(null, { status: 418, headers });
}
