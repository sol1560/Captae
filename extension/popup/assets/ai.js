import{A as e,C as t,D as n,E as r,M as i,N as a,O as o,P as s,S as c,T as l,b as u,f as d,g as f,h as p,i as m,k as h,p as g,r as _,t as v,v as y,w as b,y as x}from"./parts.js";import{a as S,i as C,n as w,r as T,t as E}from"./button.js";var D=[[`path`,{d:`M13.6656 6.49446H16C18.8284 6.49446 20.2426 6.49446 21.1213 7.37314C22 8.25182 22 9.66603 22 12.4945V14.5C22 17.3284 22 18.7426 21.1213 19.6213C20.2426 20.5 18.8284 20.5 16 20.5H8C5.17157 20.5 3.75736 20.5 2.87868 19.6213C2 18.7426 2 17.3284 2 14.5V8.99183C2 6.65409 2 5.48521 2.61604 4.67881C2.7778 4.46706 2.96706 4.2778 3.17881 4.11604C3.98521 3.5 5.15409 3.5 7.49183 3.5C8.16633 3.5 8.50358 3.5 8.81392 3.60442C8.8976 3.63257 8.97932 3.66623 9.05854 3.70518C9.35239 3.84965 9.59179 4.08719 10.0706 4.56227L10.8483 5.33389C11.4254 5.9066 11.714 6.19295 12.08 6.3437C12.446 6.49446 12.8525 6.49446 13.6656 6.49446Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],O=[[`path`,{d:`M20.302 4.25276C21.5 5.6554 21.5 7.77027 21.5 12C21.5 16.2297 21.5 18.3446 20.302 19.7472C20.1319 19.9464 19.9464 20.1319 19.7472 20.302C18.3446 21.5 16.2297 21.5 12 21.5C7.77027 21.5 5.6554 21.5 4.25276 20.302C4.05358 20.1319 3.86808 19.9464 3.69797 19.7472C2.5 18.3446 2.5 16.2297 2.5 12C2.5 7.77027 2.5 5.6554 3.69797 4.25276C3.86808 4.05358 4.05358 3.86808 4.25276 3.69797C5.6554 2.5 7.77027 2.5 12 2.5C16.2297 2.5 18.3446 2.5 19.7472 3.69797C19.9464 3.86808 20.1319 4.05358 20.302 4.25276Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M15 9L8 16`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M10 8.11274C10 8.11274 14.8288 7.70569 15.5615 8.43847C16.2943 9.17125 15.8872 14 15.8872 14`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}]],k=i(),A=s(a(),1),j=f();function M({options:e,value:t,defaultValue:n=null,onChange:r,placeholder:i=`Choose…`,label:a,hint:o,error:s,optional:c=!1,size:l=`md`,disabled:u=!1,name:d,required:f,id:m,className:h,"aria-label":_,ref:v}){let y=(0,A.useId)(),b=m??`${y}-trigger`,x=`${y}-list`,S=`${y}-label`,C=`${y}-message`,w=e=>`${y}-option-${e}`,[T,E]=(0,A.useState)(n),D=t===void 0?T:t,O=e.find(e=>e.value===D)??null,[k,M]=(0,A.useState)(!1),[F,I]=(0,A.useState)(-1),[L,re]=(0,A.useState)(null),[R,ie]=(0,A.useState)(null),z=(0,A.useRef)(null),B=(0,A.useRef)(null),V=(0,A.useRef)({text:``,at:0}),H=!!s,U=N(s)?s:N(o)?o:null,W=ee.includes(l)?l:`md`,G=t=>t>=0&&t<e.length&&!e[t].disabled,ae=()=>e.findIndex(e=>!e.disabled),oe=()=>{for(let t=e.length-1;t>=0;t--)if(!e[t].disabled)return t;return-1},se=(t,n)=>{for(let r=t+n;r>=0&&r<e.length;r+=n)if(!e[r].disabled)return r;return t},ce=t=>{if(u||!e.length)return;let n=e.findIndex(e=>e.value===D);I(t??(G(n)?n:ae())),M(!0)},K=(e=!0)=>{M(!1),ie(null),re(null),e&&z.current?.focus({preventScroll:!0})},q=n=>{if(!G(n))return;let i=e[n];t===void 0&&E(i.value),i.value!==D&&r?.(i.value,i),K()},le=()=>{let e=z.current;if(!e)return;let t=e.getBoundingClientRect(),n=window.innerHeight-t.bottom-4-8,r=t.top-4-8,i=Math.min(B.current?.scrollHeight??280,288),a=n<Math.min(i,160)&&r>n,o=Math.max(t.width,180),s=Math.min(Math.max(8,t.left),window.innerWidth-o-8);re({top:a?t.top-4:t.bottom+4,left:s,width:o,maxHeight:Math.max(120,Math.min(288,a?r:n)),up:a})};(0,A.useLayoutEffect)(()=>{if(!k)return;let e=B.current;e&&p(e),le();let t=()=>le();return window.addEventListener(`resize`,t),window.addEventListener(`scroll`,t,!0),()=>{window.removeEventListener(`resize`,t),window.removeEventListener(`scroll`,t,!0),e&&`hidePopover`in e&&e.matches(`:popover-open`)&&e.hidePopover()}},[k]),(0,A.useEffect)(()=>{if(!k)return;let e=e=>{let t=e.target;z.current?.contains(t)||B.current?.contains(t)||K(!1)};return document.addEventListener(`pointerdown`,e,!0),()=>document.removeEventListener(`pointerdown`,e,!0)},[k]),(0,A.useLayoutEffect)(()=>{if(!k||F<0)return;let e=B.current?.querySelector(`[data-index="${F}"]`);e&&(ie({top:e.offsetTop,height:e.offsetHeight}),e.scrollIntoView({block:`nearest`}))},[F,k,L]);let J=t=>{let n=Date.now();V.current.text=n-V.current.at>700?t:V.current.text+t,V.current.at=n;let r=V.current.text.toLowerCase(),i=k?F:e.findIndex(e=>e.value===D),a=[...e.keys()].map(t=>(t+i+ +(r.length===1)+e.length)%e.length).find(t=>G(t)&&e[t].label.toLowerCase().startsWith(r));a!==void 0&&(k?I(a):q(a))};return(0,j.jsxs)(`div`,{className:[`ui-sel`,h].filter(Boolean).join(` `),"data-size":W,"data-open":k||void 0,"data-invalid":H||void 0,"data-disabled":u||void 0,children:[(0,j.jsx)(`style`,{href:`ui-select`,precedence:`default`,children:P}),a!=null&&(0,j.jsxs)(`div`,{className:`ui-sel__head`,children:[(0,j.jsx)(`label`,{className:`ui-sel__label`,id:S,htmlFor:b,children:a}),c&&(0,j.jsx)(`span`,{className:`ui-sel__optional`,children:`Optional`})]}),(0,j.jsxs)(`button`,{ref:e=>{z.current=e,typeof v==`function`?v(e):v&&(v.current=e)},id:b,type:`button`,className:`ui-sel__trigger`,role:`combobox`,"aria-haspopup":`listbox`,"aria-expanded":k,"aria-controls":x,"aria-activedescendant":k&&F>=0?w(F):void 0,"aria-label":_,"aria-labelledby":_||a==null?void 0:`${S} ${b}`,"aria-describedby":U?C:void 0,"aria-invalid":H||void 0,"aria-required":f||void 0,disabled:u,onClick:()=>k?K():ce(),onKeyDown:e=>{if(!u){if(!k)e.key===`ArrowDown`||e.key===`ArrowUp`||e.key===`Enter`||e.key===` `?(e.preventDefault(),ce()):e.key.length!==1||e.metaKey||e.ctrlKey||e.altKey||J(e.key);else switch(e.key){case`ArrowDown`:e.preventDefault(),I(e=>se(e,1));break;case`ArrowUp`:e.preventDefault(),I(e=>se(e,-1));break;case`Home`:case`PageUp`:e.preventDefault(),I(ae());break;case`End`:case`PageDown`:e.preventDefault(),I(oe());break;case`Enter`:case` `:e.preventDefault(),e.key===` `&&Date.now()-V.current.at<700?J(` `):q(F);break;case`Escape`:e.preventDefault(),K();break;case`Tab`:K(!1);break;default:e.key.length!==1||e.metaKey||e.ctrlKey||e.altKey||J(e.key)}}},children:[O?.icon&&(0,j.jsx)(`span`,{className:`ui-sel__icon`,"aria-hidden":`true`,children:O.icon}),(0,j.jsx)(`span`,{className:`ui-sel__value`,"data-empty":O?void 0:``,title:O?.label,children:O?O.label:i}),(0,j.jsx)(`span`,{className:`ui-sel__chevron`,"aria-hidden":`true`,children:(0,j.jsx)(te,{})})]}),d&&(0,j.jsx)(`input`,{type:`hidden`,name:d,value:D??``}),k&&(0,j.jsx)(g,{from:()=>z.current,className:[`ui-sel`,h].filter(Boolean).join(` `),children:(0,j.jsxs)(`div`,{ref:B,id:x,className:`ui-sel__list`,role:`listbox`,"aria-labelledby":a==null?void 0:S,"aria-label":a==null?_??i:void 0,popover:`manual`,"data-up":L?.up||void 0,style:L?{top:L.up?void 0:L.top,bottom:L.up?window.innerHeight-L.top:void 0,left:L.left,width:L.width,maxHeight:L.maxHeight}:void 0,onPointerLeave:()=>I(-1),children:[R&&(0,j.jsx)(`span`,{className:`ui-sel__glow`,"aria-hidden":`true`,style:{transform:`translateY(${R.top}px)`,height:R.height}}),e.map((e,t)=>(0,j.jsxs)(`div`,{id:w(t),className:`ui-sel__option`,role:`option`,"data-index":t,"aria-selected":e.value===D,"aria-disabled":e.disabled||void 0,"data-active":t===F||void 0,onPointerMove:()=>e.disabled||t===F||I(t),onPointerDown:e=>e.preventDefault(),onClick:()=>q(t),children:[e.icon&&(0,j.jsx)(`span`,{className:`ui-sel__icon`,"aria-hidden":`true`,children:e.icon}),(0,j.jsxs)(`span`,{className:`ui-sel__text`,children:[(0,j.jsx)(`span`,{className:`ui-sel__option-label`,children:e.label}),e.description&&(0,j.jsx)(`span`,{className:`ui-sel__option-hint`,children:e.description})]}),(0,j.jsx)(`span`,{className:`ui-sel__check`,"aria-hidden":`true`,children:e.value===D&&(0,j.jsx)(ne,{})})]},e.value))]})}),U&&(0,j.jsx)(`p`,{className:`ui-sel__message`,id:C,"aria-live":N(s)?`polite`:void 0,children:U},N(s)?`error`:`hint`)]})}var ee=[`sm`,`md`,`lg`],N=e=>e!=null&&typeof e!=`boolean`&&e!==``;function te(){return(0,j.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`14`,height:`14`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.8`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,j.jsx)(`path`,{d:`m7 10 5 5 5-5`})})}function ne(){return(0,j.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`14`,height:`14`,fill:`none`,stroke:`currentColor`,strokeWidth:`2`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,j.jsx)(`path`,{className:`ui-sel__tick`,d:`M5 12.5 9.5 17 19 7`,pathLength:1})})}var P=`
/* Colors and motion as variables – override them on .ui-sel (see Theming in the docs) */
.ui-sel {
  --ui-sel-title: var(--aui-ink, #171717);
  --ui-sel-ink: var(--aui-ink, #171717);
  --ui-sel-subtle: var(--aui-muted, #8f8f8f);
  --ui-sel-faint: var(--aui-placeholder, #b5b5b5);
  --ui-sel-icon: var(--aui-muted, #8f8f8f);
  --ui-sel-surface: var(--aui-surface, #ffffff);
  --ui-sel-menu: var(--aui-surface, #ffffff);
  --ui-sel-line: var(--aui-border, #e6e6e8);
  --ui-sel-edge: var(--aui-border-strong, #d4d4d8);
  --ui-sel-edge-open: var(--aui-border-strong, #b4b4bb);
  --ui-sel-glow: #f4f4f5;
  --ui-sel-readonly: #fafafa;
  --ui-sel-shadow-menu: 0 0 0 1px rgba(0, 0, 0, 0.06), 0 18px 40px -12px rgba(0, 0, 0, 0.18), 0 4px 12px -4px rgba(0, 0, 0, 0.06);
  --ui-sel-danger: var(--aui-danger, #c4320a);
  --ui-sel-danger-edge: #ff8a7a;
  --ui-sel-danger-wash: color-mix(in srgb, var(--aui-red, #f04438) 4%, transparent);
  --ui-sel-focus: var(--aui-focus, rgba(0, 96, 226, 0.7));
  --ui-sel-ease: cubic-bezier(0.22, 1, 0.36, 1);

  --h: 36px;
  --px: 12px;
  --fs: 13.5px;
  --radius: var(--aui-radius, 10px);

  display: flex;
  flex-direction: column;
  gap: 7px;
  min-width: 0;
  font-family: var(--aui-font, "Inter", "InterVariable", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
  font-size: 13.5px;
  line-height: 20px;
  color: var(--ui-sel-ink);
  -webkit-font-smoothing: antialiased;
}
.ui-sel[data-size="sm"] { --h: 32px; --px: 10px; --fs: 13px; --radius: calc(var(--aui-radius, 10px) - 1px); }
.ui-sel[data-size="lg"] { --h: 40px; --px: 14px; --fs: 14px; --radius: calc(var(--aui-radius, 10px) + 2px); }
/* Touch screens: a comfortable tap height and 16px text */
@media (pointer: coarse) {
  .ui-sel { --fs: 16px; }
  .ui-sel[data-size="sm"] { --h: 36px; }
  .ui-sel[data-size="md"] { --h: 40px; }
  .ui-sel[data-size="lg"] { --h: 44px; }
}

.ui-sel__head { display: flex; align-items: baseline; gap: 6px; min-width: 0; padding: 0 2px; }
.ui-sel__label { min-width: 0; font-size: 13px; font-weight: 500; color: var(--ui-sel-title); overflow-wrap: anywhere; cursor: default; }
.ui-sel__optional { flex: none; font-size: 12px; line-height: 16px; color: var(--ui-sel-subtle); }

/* The field: the Text Field's look – white with a 1px gray edge that darkens on hover and while open */
.ui-sel__trigger {
  display: flex;
  align-items: center;
  gap: 8px;
  box-sizing: border-box;
  width: 100%;
  height: var(--h);
  min-width: 0;
  margin: 0;
  padding: 0 calc(var(--px) - 2px) 0 var(--px);
  border: 0;
  border-radius: var(--radius);
  background: var(--ui-sel-surface);
  box-shadow: 0 0 0 1px var(--ui-sel-line), 0 1px 2px rgba(0, 0, 0, 0.04);
  font: inherit;
  font-size: var(--fs);
  color: var(--ui-sel-ink);
  text-align: start;
  cursor: pointer;
  -webkit-tap-highlight-color: transparent;
  transition: box-shadow 140ms ease, background-color 140ms ease;
}
.ui-sel__trigger:hover { box-shadow: 0 0 0 1px var(--ui-sel-edge), 0 1px 2px rgba(0, 0, 0, 0.04); }
.ui-sel[data-open] .ui-sel__trigger { box-shadow: 0 0 0 1px var(--ui-sel-edge-open), 0 1px 2px rgba(0, 0, 0, 0.04); }
.ui-sel__trigger:focus-visible { outline: 2px solid var(--ui-sel-focus); outline-offset: 2px; }
.ui-sel[data-invalid] .ui-sel__trigger { background: var(--ui-sel-danger-wash); box-shadow: 0 0 0 1px var(--ui-sel-danger-edge), 0 1px 2px rgba(0, 0, 0, 0.04); }
.ui-sel__trigger:disabled { background: var(--ui-sel-readonly); box-shadow: 0 0 0 1px var(--ui-sel-line); cursor: not-allowed; }
.ui-sel[data-disabled] { opacity: 0.55; }

.ui-sel__value { flex: 1; min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.ui-sel__value[data-empty] { color: var(--ui-sel-faint); }
.ui-sel__icon { display: grid; flex: none; place-items: center; width: 16px; height: 16px; color: var(--ui-sel-icon); }
.ui-sel__icon > svg, .ui-sel__icon > img { display: block; width: 16px; height: 16px; }
.ui-sel__chevron { display: grid; flex: none; place-items: center; width: 16px; height: 16px; color: var(--ui-sel-icon); transition: transform 240ms var(--ui-sel-ease); }
.ui-sel[data-open] .ui-sel__chevron { transform: rotate(180deg); }

/* The list: a white card in the top layer, at the field's edge */
.ui-sel__list {
  position: fixed;
  inset: auto;
  z-index: 1000;
  box-sizing: border-box;
  margin: 0;
  padding: 5px;
  border: 0;
  border-radius: 14px;
  background: var(--ui-sel-menu);
  box-shadow: var(--ui-sel-shadow-menu);
  color: var(--ui-sel-ink);
  font: inherit;
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
  transform-origin: top center;
  animation: ui-sel-in 200ms var(--ui-sel-ease) both;
}
.ui-sel__list[data-up] { transform-origin: bottom center; }
.ui-sel__list::backdrop { display: none; }

/* One soft highlight that glides between the rows */
.ui-sel__glow {
  position: absolute;
  top: 0;
  left: 5px;
  right: 5px;
  border-radius: 9px;
  background: var(--ui-sel-glow);
  pointer-events: none;
  transition: transform 180ms var(--ui-sel-ease), height 180ms var(--ui-sel-ease);
}

.ui-sel__option {
  position: relative;
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 34px;
  padding: 7px 10px;
  box-sizing: border-box;
  border-radius: 9px;
  font-size: 13.5px;
  line-height: 20px;
  cursor: pointer;
  user-select: none;
}
.ui-sel__option[aria-disabled] { color: var(--ui-sel-faint); cursor: default; }
.ui-sel__option[aria-disabled] .ui-sel__icon { opacity: 0.5; }
.ui-sel__text { display: grid; flex: 1; min-width: 0; }
.ui-sel__option-label { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.ui-sel__option[aria-selected="true"] .ui-sel__option-label { font-weight: 500; }
.ui-sel__option-hint { overflow: hidden; font-size: 12px; line-height: 16px; white-space: nowrap; text-overflow: ellipsis; color: var(--ui-sel-subtle); }
.ui-sel__check { display: grid; flex: none; place-items: center; width: 16px; height: 16px; color: var(--ui-sel-ink); }
.ui-sel__tick { stroke-dasharray: 1; animation: ui-sel-draw 280ms 40ms var(--ui-sel-ease) both; }
@media (pointer: coarse) {
  .ui-sel__option { min-height: 40px; font-size: 15px; }
}

.ui-sel__message { margin: 0; padding: 0 2px; font-size: 12.5px; line-height: 17px; color: var(--ui-sel-subtle); overflow-wrap: anywhere; animation: ui-sel-message 260ms var(--ui-sel-ease); }
.ui-sel[data-invalid] .ui-sel__message { color: var(--ui-sel-danger); }

@keyframes ui-sel-in {
  from { opacity: 0; transform: translateY(-4px) scale(0.98); }
}
.ui-sel__list[data-up] { animation-name: ui-sel-in-up; }
@keyframes ui-sel-in-up {
  from { opacity: 0; transform: translateY(4px) scale(0.98); }
}
@keyframes ui-sel-draw {
  from { stroke-dashoffset: 1; }
  to { stroke-dashoffset: 0; }
}
@keyframes ui-sel-message {
  from { opacity: 0; transform: translateY(-3px); filter: blur(2px); }
}

@media (prefers-reduced-motion: reduce) {
  .ui-sel *, .ui-sel__list { animation-duration: 1ms !important; }
  .ui-sel__glow, .ui-sel__chevron, .ui-sel__trigger { transition-duration: 1ms; }
}

/* Dark mode: follows a .dark class or data-theme="dark" on any ancestor, e.g. <html> */
:where(.dark, [data-theme="dark"]) .ui-sel {
  --ui-sel-title: var(--aui-ink, #ededed);
  --ui-sel-ink: var(--aui-ink, #ededed);
  --ui-sel-subtle: var(--aui-muted, #8b8b92);
  --ui-sel-faint: var(--aui-placeholder, #5c5c63);
  --ui-sel-icon: var(--aui-muted, #8b8b92);
  --ui-sel-surface: var(--aui-surface, #19191b);
  --ui-sel-menu: var(--aui-surface, #19191b);
  --ui-sel-line: var(--aui-border, #2a2a2e);
  --ui-sel-edge: var(--aui-border-strong, #3a3a40);
  --ui-sel-edge-open: var(--aui-border-strong, #4e4e55);
  --ui-sel-glow: #26262a;
  --ui-sel-readonly: #151517;
  --ui-sel-shadow-menu: 0 0 0 1px rgba(255, 255, 255, 0.06), 0 18px 40px -12px rgba(0, 0, 0, 0.6);
  --ui-sel-danger: var(--aui-danger, #ff8a7a);
  --ui-sel-danger-edge: color-mix(in srgb, var(--aui-red, #ff6b5f) 45%, transparent);
  --ui-sel-danger-wash: color-mix(in srgb, var(--aui-red, #ff6b5f) 6%, transparent);
  --ui-sel-focus: var(--aui-focus, rgba(77, 141, 255, 0.8));
}
`,F=[`Thinking`,`Searching the web`,`Reading sources`,`Writing response`],I=Array.from({length:8},(e,t)=>t),L=e=>{if(e<60)return`${e}s`;let t=Math.floor(e/60);if(t<60)return`${t}m ${e%60}s`;let n=Math.floor(t/60);return n<24?`${n}h ${String(t%60).padStart(2,`0`)}m`:`${Math.floor(n/24)}d ${n%24}h`};function re({phases:e=F,interval:t=2200,phase:n,loop:r=!1,done:i=!1,doneLabel:a=e=>`Thought for ${L(e)}`,size:o=`md`,variant:s=`pill`,className:c}){let l=Array.isArray(e)?e.map(e=>String(e??``)):[],u=l.length?l:F.slice(0,1),d=Number.isFinite(t)&&t>0?Math.max(t,200):2200,[f,p]=(0,A.useState)(0),[m,h]=(0,A.useState)(()=>Date.now()),[g,_]=(0,A.useState)(null),v=g??Math.max(1,Math.round((Date.now()-m)/1e3));i&&g===null&&_(v),!i&&g!==null&&(_(null),h(Date.now()),p(0)),(0,A.useEffect)(()=>{if(i||n!==void 0&&Number.isFinite(n)||u.length<2)return;let e=window.setInterval(()=>{p(e=>e+1<u.length?e+1:r?0:e)},d);return()=>window.clearInterval(e)},[i,n,u.length,d,r]);let y=Math.min(Math.max(n!==void 0&&Number.isFinite(n)?Math.floor(n):f,0),Math.max(u.length-1,0)),b=String((i?typeof a==`function`?a(v):a:u[y])??``),[x,S]=(0,A.useState)({key:0,text:b}),[C,w]=(0,A.useState)(null);b!==x.text&&(w(x),S({key:x.key+1,text:b}));let T=(0,A.useRef)(null),E=(0,A.useRef)(null),D=(0,A.useRef)(null),O=(0,A.useRef)(!1),k=(0,A.useRef)(()=>{});return k.current=()=>{let e=T.current,t=E.current,n=D.current;if(!e||!t||!n)return;let r=n.scrollWidth+1,i=e.parentElement,a={width:t.style.width,transition:t.style.transition};t.style.transition=`none`,t.style.width=`${r}px`;let o=i?getComputedStyle(i):null,s=i&&o?i.clientWidth-parseFloat(o.paddingLeft)-parseFloat(o.paddingRight):0,c=i?Math.floor(s-(e.offsetWidth-t.offsetWidth)):r;t.style.width=a.width,t.getBoundingClientRect(),t.style.transition=a.transition;let l=c>0&&r>c;e.toggleAttribute(`data-cut`,l),t.style.width=`${l?c:r}px`},(0,A.useLayoutEffect)(()=>{let e=E.current;e&&(O.current||(e.style.transition=`none`),k.current(),O.current||=(e.getBoundingClientRect(),e.style.transition=``,!0))},[x.key]),(0,A.useEffect)(()=>{let e=T.current?.parentElement;if(!e||typeof ResizeObserver>`u`)return;let t=new ResizeObserver(()=>k.current());return t.observe(e),()=>t.disconnect()},[]),(0,j.jsxs)(`span`,{ref:T,className:[`ui-tl`,c].filter(Boolean).join(` `),"data-size":o,"data-variant":s,"data-done":i||void 0,role:`status`,"aria-live":`polite`,children:[(0,j.jsx)(`style`,{href:`ui-thinking-loader`,precedence:`default`,children:R}),(0,j.jsxs)(`span`,{className:`ui-tl__icon`,"aria-hidden":`true`,children:[(0,j.jsx)(`svg`,{className:`ui-tl__spinner`,viewBox:`0 0 16 16`,children:I.map(e=>(0,j.jsx)(`line`,{x1:`8`,y1:`1.75`,x2:`8`,y2:`4.75`,transform:`rotate(${e*45} 8 8)`,style:{animationDelay:`${(e-8)*100}ms`}},e))}),(0,j.jsx)(`svg`,{className:`ui-tl__check`,viewBox:`0 0 16 16`,children:(0,j.jsx)(`path`,{d:`M3.5 8.4 6.6 11.3 12.5 4.9`,pathLength:1})})]}),(0,j.jsxs)(`span`,{ref:E,className:`ui-tl__text`,children:[C&&(0,j.jsx)(`span`,{className:`ui-tl__label ui-tl__label--out`,"aria-hidden":`true`,dir:`auto`,onAnimationEnd:()=>w(null),children:C.text},C.key),(0,j.jsx)(`span`,{ref:D,className:[`ui-tl__label`,x.key>0&&`ui-tl__label--in`,!i&&`ui-tl__shine`].filter(Boolean).join(` `),"data-text":x.text,title:x.text,dir:`auto`,children:x.text},x.key)]})]})}var R=`
.ui-tl {
  --ui-tl-ink: var(--aui-ink, #171717);
  --ui-tl-text: var(--aui-muted, #6b6b6b);
  --ui-tl-ray: #171717;
  --ui-tl-bg: var(--aui-surface, #ffffff);
  --ui-tl-line: var(--aui-border, #e7e7e7);
  --ui-tl-shine: rgba(255, 255, 255, 0.82);
  --ui-tl-done: #171717;
  --ui-tl-ease: var(--aui-ease, cubic-bezier(0.22, 1, 0.36, 1));
  --ui-tl-h: 34px;
  --ui-tl-font: 14px;
  --ui-tl-icon: 15px;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  box-sizing: border-box;
  height: var(--ui-tl-h);
  padding: 0 15px 0 12px;
  border-radius: 999px;
  background: var(--ui-tl-bg);
  box-shadow: var(--aui-shadow-card, inset 0 0 0 1px var(--ui-tl-line), 0 1px 2px rgba(0, 0, 0, 0.04));
  color: var(--ui-tl-text);
  font-family: var(--aui-font, "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
  font-size: var(--ui-tl-font);
  font-weight: 450;
  line-height: 1;
  letter-spacing: -0.006em;
  max-width: 100%;
  vertical-align: middle;
  -webkit-font-smoothing: antialiased;
}
.ui-tl[data-size="sm"] {
  --ui-tl-h: 28px;
  --ui-tl-font: 13px;
  --ui-tl-icon: 13px;
  gap: 7px;
  padding: 0 12px 0 10px;
}
.ui-tl[data-variant="plain"] {
  padding: 0;
  background: none;
  box-shadow: none;
}

/* Spinner and check share one square and swap with a little scale */
.ui-tl__icon {
  position: relative;
  flex: none;
  width: var(--ui-tl-icon);
  height: var(--ui-tl-icon);
}
.ui-tl__icon svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  overflow: visible;
  transition: opacity 240ms ease, transform 420ms var(--ui-tl-ease);
}
.ui-tl__spinner line {
  stroke: var(--ui-tl-ray);
  stroke-width: 1.6;
  stroke-linecap: round;
  opacity: 0.18;
  animation: ui-tl-ray 800ms linear infinite;
}
.ui-tl__check {
  opacity: 0;
  transform: scale(0.6);
  fill: none;
  stroke: var(--ui-tl-done);
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.ui-tl__check path {
  stroke-dasharray: 1;
  stroke-dashoffset: 1;
}
.ui-tl[data-done] .ui-tl__spinner {
  opacity: 0;
  transform: scale(0.6) rotate(-45deg);
}
.ui-tl[data-done] .ui-tl__check {
  opacity: 1;
  transform: none;
}
.ui-tl[data-done] .ui-tl__check path {
  animation: ui-tl-draw 360ms var(--ui-tl-ease) 120ms forwards;
}

/* The text box glides to the width of the incoming label; labels roll through it */
/* min-width 0: in a narrow container the box gives way and the label ends in "…" */
.ui-tl__text {
  position: relative;
  display: block;
  min-width: 0;
  height: 1.3em;
  overflow: hidden;
  transition: width 460ms var(--ui-tl-ease);
}
.ui-tl__label {
  position: absolute;
  top: 0;
  left: 0;
  line-height: 1.3em;
  white-space: nowrap;
}
.ui-tl[data-cut] .ui-tl__label {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ui-tl[data-done] .ui-tl__label {
  color: var(--ui-tl-ink);
}
.ui-tl__label--in {
  animation: ui-tl-in 460ms var(--ui-tl-ease) both;
}
.ui-tl__label--out {
  animation: ui-tl-out 320ms var(--ui-tl-ease) both;
}

/* A soft light sweeping over the label while it works */
.ui-tl__shine::after {
  content: attr(data-text);
  content: attr(data-text) / "";
  position: absolute;
  inset: 0;
  white-space: nowrap;
  color: transparent;
  background: linear-gradient(90deg, transparent 38%, var(--ui-tl-shine) 50%, transparent 62%) 100% 0 / 300% 100% no-repeat;
  -webkit-background-clip: text;
  background-clip: text;
  animation: ui-tl-sweep 1.8s linear infinite;
  pointer-events: none;
}

@keyframes ui-tl-ray {
  0% { opacity: 1; }
  100% { opacity: 0.18; }
}
@keyframes ui-tl-in {
  from { opacity: 0; transform: translateY(70%); filter: blur(3px); }
  to { opacity: 1; transform: none; filter: none; }
}
@keyframes ui-tl-out {
  from { opacity: 1; transform: none; filter: none; }
  to { opacity: 0; transform: translateY(-70%); filter: blur(3px); }
}
@keyframes ui-tl-draw {
  to { stroke-dashoffset: 0; }
}
@keyframes ui-tl-sweep {
  from { background-position: 100% 0; }
  to { background-position: 0% 0; }
}

@media (prefers-reduced-motion: reduce) {
  .ui-tl *,
  .ui-tl *::after {
    animation-duration: 1ms !important;
    animation-delay: 0ms !important;
    animation-iteration-count: 1 !important;
    transition-duration: 1ms !important;
  }
  .ui-tl__spinner line { opacity: 0.6; }
  .ui-tl__shine::after { display: none; }
  .ui-tl__check path { stroke-dashoffset: 0; }
}

/* Dark mode: follows a .dark class or data-theme="dark" on any ancestor, e.g. <html> */
:where(.dark, [data-theme="dark"]) .ui-tl {
  --ui-tl-ink: var(--aui-ink, #ededed);
  --ui-tl-text: var(--aui-muted, #8f8f8f);
  --ui-tl-ray: #ededed;
  --ui-tl-bg: var(--aui-surface, #161618);
  --ui-tl-line: var(--aui-border, rgba(255, 255, 255, 0.1));
  --ui-tl-shine: rgba(255, 255, 255, 0.95);
  --ui-tl-done: #ededed;
}
`;async function ie(e,t){let n=await fetch(`${e}/v1/models`,{signal:t});if(!n.ok)throw Error(`HTTP ${n.status}`);return((await n.json()).data??[]).filter(e=>!e.modalities?.input||e.modalities.input.includes(`image`)).map(e=>({id:e.id,name:e.display_name||e.id}))}async function z(e,t,n,r,i){let a=await fetch(`${e}/v1/chat/completions`,{method:`POST`,headers:{"Content-Type":`application/json`},body:JSON.stringify({model:t,messages:n,stream:!0,stream_options:{include_usage:!0},max_tokens:32e3,temperature:.2}),signal:i});if(!a.ok||!a.body){let e=await a.text().catch(()=>``),t=e.slice(0,300);try{t=JSON.parse(e).error?.message||t}catch{}throw Object.assign(Error(t||`HTTP ${a.status}`),{status:a.status})}let o=a.body.getReader(),s=new TextDecoder,c=``,l=``,u=0;for(;;){let{value:e,done:t}=await o.read();if(t)break;c+=s.decode(e,{stream:!0});let n;for(;(n=c.indexOf(`
`))>=0;){let e=c.slice(0,n).trim();if(c=c.slice(n+1),!e.startsWith(`data:`))continue;let t=e.slice(5).trim();if(t!==`[DONE]`)try{let e=JSON.parse(t),n=e.choices?.[0]?.delta?.content;if(typeof n==`string`&&n&&(l+=n,r(l)),e.usage&&(u=(e.usage.prompt_tokens||0)+(e.usage.completion_tokens||0)),e.error)throw Error(e.error.message||String(e.error))}catch(e){if(e instanceof SyntaxError)continue;throw e}}}return{text:l,tokens:u}}var B=`<<<FILE `,V=`<<<END FILE>>>`,H=`You rebuild an existing web page as a clean, editable static project that a person will keep working on.

You get:
- screenshots of the original page, top to bottom;
- an outline of its visible elements, one per line, indented by nesting: tag, [x,y,width,height] in CSS pixels, the computed styles that differ from the parent (c color, bg background-color, ff font-family, fs font-size, fw font-weight, lh line-height, ls letter-spacing, ta text-align, r border-radius, sh box-shadow, d display, fd flex-direction, jc justify-content, ai align-items, gap, p padding, bgimg background image), the element's own text in 「」, and image/link references;
- the fonts the page uses and the local asset files you may reference.

Write:
- index.html and styles.css; add script.js only when an interaction really needs it (menus, tabs, carousels). No frameworks, no build step, no external URLs or CDNs.
- Reference images, SVGs and fonts only by the asset paths given (for example assets/i3.png). Load fonts with @font-face from the given files and keep the original family names, with sensible fallbacks.
- Semantic HTML, readable class names, CSS custom properties for the main colors and spacing. Lay it out with flexbox/grid, not absolute positioning, so it stays editable and responsive.
- Match the original at the given viewport width: every section top to bottom, the same text, positions, sizes, spacing, colors, font sizes, weights and line heights. Where the original shows video or canvas, use the given poster image or a block of the right size and color.
- Keep links' href values as in the outline.

Output only files, in exactly this format, with nothing before, between or after them:
${B}index.html>>>
...file content...
${V}
${B}styles.css>>>
...file content...
${V}`,U=18e4;function W(e,t){let n=e.fonts.filter(e=>e.file).map(e=>`- "${e.family}" weight ${e.weight} style ${e.style}: ${e.file}`),r=[...e.assets.filter(e=>!e.name.startsWith(`assets/f`)).map(e=>`- ${e.name} (from ${e.url.slice(0,160)})`),...e.svgs.map(e=>`- ${e.name} (an inline SVG from the page)`)],i=e.text.length>U?e.text.slice(0,U)+`
… (outline cut)`:e.text;return[`Page: ${e.title} (${e.url})`,`Viewport width: ${e.width} CSS px. Page height: ${e.height} CSS px. Each screenshot covers about ${t} CSS px of the page.`,``,`Fonts:`,n.length?n.join(`
`):`- (none recorded: use system fonts that look closest)`,``,`Assets you may reference:`,r.length?r.join(`
`):`- (none)`,``,`Outline:`,i].join(`
`)}var G=e=>({type:`image_url`,image_url:{url:e}});function ae(e,t,n){return[{role:`system`,content:H},{role:`user`,content:[{type:`text`,text:W(e,n)+`

Screenshots of the original page follow, top to bottom.`},...t.map(G)]}]}function oe(e,t,n,r){let i=t.regions.slice(0,8).map(([e,t])=>`y ${Math.round(e)}–${Math.round(t)} px`).join(`, `);return[...e,{role:`assistant`,content:t.files.map(e=>`${B}${e.path}>>>\n${e.text}\n${V}`).join(`
`)},{role:`user`,content:[{type:`text`,text:`Your version rendered at ${r.width} px wide differs from the original on ${(t.diff*100).toFixed(1)}% of the page`+(i?`, most around ${i}`:``)+`. The screenshots below show your version, top to bottom, with the differing areas boxed in red. Compare them with the original screenshots above and fix the differences: missing or extra sections, wrong sizes, spacing, colors, fonts, images. Output all files again in full, in the same format.`},...n.map(G)]}]}function se(e){let t=[],n=0;for(;;){let r=e.indexOf(B,n);if(r<0)break;let i=e.indexOf(`>>>`,r+8);if(i<0)break;let a=e.slice(r+8,i).trim(),o=e.indexOf(V,i+3),s=e.slice(i+3,o<0?e.length:o).replace(/^\r?\n/,``).replace(/\r?\n$/,``);if((/^[\w-]+\.(html|css|js)$/.test(a)||/^assets\/[\w./-]+$/.test(a))&&t.push({path:a,text:s}),o<0)break;n=o+14}return t}function ce(e,t){let n=e.map(e=>e.text).join(`
`);return t.assets.filter(e=>n.includes(e.name)).map(e=>({url:e.url,to:e.name}))}function K(e,t){let n=e.map(e=>e.text).join(`
`);return t.svgs.filter(e=>n.includes(e.name)).map(e=>({path:e.name,text:e.svg}))}var q=e=>new Promise((t,n)=>{let r=new Image;r.onload=()=>t(r),r.onerror=()=>n(Error(`image`)),r.src=e});async function le(e,t,n=6,r=1600){let i=await q(e),a=i.naturalWidth/t,o=i.naturalHeight/a,s=Math.min(n,Math.max(1,Math.ceil(o/r))),c=o/s,l=Math.min(1280,t),u=l/t,d=[];for(let e=0;e<s;e++){let t=document.createElement(`canvas`);t.width=l,t.height=Math.round(c*u),t.getContext(`2d`).drawImage(i,0,e*c*a,i.naturalWidth,c*a,0,0,t.width,t.height),d.push(t.toDataURL(`image/jpeg`,.82))}return{urls:d,sliceH:Math.round(c)}}var J=320,Y=8;async function ue(e,t,n){let[r,i]=await Promise.all([q(e),q(t)]),a=Math.round(r.naturalHeight*J/r.naturalWidth),o=Math.round(i.naturalHeight*J/i.naturalWidth),s=Math.max(a,o),c=(e,t)=>{let n=document.createElement(`canvas`);n.width=J,n.height=s;let r=n.getContext(`2d`,{willReadFrequently:!0});return r.fillStyle=`#808080`,r.fillRect(0,0,J,s),r.drawImage(e,0,0,J,t),r.getImageData(0,0,J,s).data},l=c(r,a),u=c(i,o),d=J/Y,f=Math.ceil(s/Y),p=0,m=Array(f).fill(0);for(let e=0;e<f;e++)for(let t=0;t<d;t++){let n=0,r=0;for(let i=e*Y;i<Math.min(s,e*Y+Y);i++)for(let e=t*Y;e<t*Y+Y;e++){let t=(i*J+e)*4;n+=Math.abs(l[t]-u[t])+Math.abs(l[t+1]-u[t+1])+Math.abs(l[t+2]-u[t+2]),r++}(e*Y>=Math.min(a,o)||n/r/3>28)&&(p++,m[e]++)}let h=n/J,g=[],_=-1;for(let e=0;e<=f;e++){let t=e<f&&m[e]>d/4;t&&_<0&&(_=e),!t&&_>=0&&(g.push([_*Y*h,e*Y*h]),_=-1)}g.sort((e,t)=>t[1]-t[0]-(e[1]-e[0]));let v=document.createElement(`canvas`);v.width=i.naturalWidth,v.height=i.naturalHeight;let y=v.getContext(`2d`);y.drawImage(i,0,0);let b=i.naturalWidth/n;y.strokeStyle=`rgba(230, 30, 30, 0.9)`,y.lineWidth=Math.max(2,3*b);for(let[e,t]of g)y.strokeRect(y.lineWidth,e*b,v.width-2*y.lineWidth,Math.min(v.height,t*b)-e*b);return{diff:p/(d*f),regions:g,marked:v.toDataURL(`image/jpeg`,.85)}}var de=3,fe=.03,pe=`captae:aiModel`,me=e=>`${r(e*100,1)}%`,he=e=>e>=1e3?`${Math.round(e/1e3)}k`:String(e),X=(e,t,n)=>fetch(`${e.base}${t}`,{headers:{"x-captae-token":e.token},signal:n}),ge=async(e,t,n)=>{let r=await X(e,t,n);if(!r.ok)throw Error(`HTTP ${r.status}`);return r.json()},_e=(e,t)=>`${e.base}/__captae/enter?${new URLSearchParams({t:e.token,to:t})}`;async function ve(e,t,n){let r=await X(e,t,n);if(!r.ok)throw Error(`HTTP ${r.status}`);return URL.createObjectURL(await r.blob())}var ye=/Mac/.test(navigator.platform)?l(`废纸篓`):/Win/.test(navigator.platform)?l(`回收站`):l(`回收站§GNOME、KDE 里的叫法（英文是 Trash）`);function be(){let t=(0,A.useMemo)(()=>new URLSearchParams(location.search),[]),[n,r]=(0,A.useState)(null),[i,a]=(0,A.useState)(!0),[o,s]=(0,A.useState)(``),[c,l]=(0,A.useState)([]),[u,f]=(0,A.useState)(()=>localStorage.getItem(pe)||``),[p,h]=(0,A.useState)([]),[g,y]=(0,A.useState)(Number(t.get(`asset`))||null),[b,k]=(0,A.useState)(null),[ee,N]=(0,A.useState)(null),[te,ne]=(0,A.useState)(0),[P,F]=(0,A.useState)(``),[I,L]=(0,A.useState)(`idle`),[R,B]=(0,A.useState)(0),[V,H]=(0,A.useState)(0),[U,W]=(0,A.useState)([]),[G,q]=(0,A.useState)(null),[J,Y]=(0,A.useState)(``),X=(0,A.useRef)(null),be=(0,A.useCallback)(async()=>{a(!0),r(null);try{let e=await x({t:`magpie`}).catch(()=>null);if(!e)return r(`magpie`);let t=await ie(e.url).catch(()=>null);if(!t||!t.length)return r(`magpie`);s(e.url),l(t),f(e=>t.some(t=>t.id===e)?e:t[0].id);let n=await x({t:`web-sites`}).catch(()=>null);if(!n)return r(`app`);if(!n.length)return r(`nosites`);h(n),y(e=>e&&n.some(t=>t.id===e)?e:n[0].id)}finally{a(!1)}},[]);(0,A.useEffect)(()=>{be()},[be]),(0,A.useEffect)(()=>{if(g==null)return;let e=!0;return N(null),F(``),ne(0),x({t:`site-base`,id:g}).then(async t=>{let n={base:t.base,token:t.token},r=await ge(n,`/__captae/manifest`);e&&(k(n),N(r))}).catch(t=>e&&Y(t.message)),()=>{e=!1}},[g]);let xe=ee?.pages.filter(e=>e.shot)??[],Z=xe[te];(0,A.useEffect)(()=>{if(!b||!Z)return;let e=!0,t=``;return ve(b,`/__captae/${Z.shot}`).then(n=>{t=n,e&&F(n)}).catch(()=>void 0),()=>{e=!1,t&&URL.revokeObjectURL(t)}},[b,Z]);let Se=e=>{f(e),localStorage.setItem(pe,e)},Q=I===`read`||I===`write`||I===`shot`,Ce=async(e,t,n)=>{let r=await x({t:`site-project`,id:g,fresh:n,clear:!n,files:[...e,...K(e,t)],copies:ce(e,t)});return h(e=>e.map(e=>e.id===g?{...e,project:!0}:e)),r},we=async()=>{if(!Z||g==null||!b)return;let t=new AbortController;X.current=t,Y(``),W([]),q(null),B(0),L(`read`);let n=[];try{let r=Z.outline?await ge(b,`/__captae/${Z.outline}`,t.signal):{url:Z.url,title:Z.title,width:1280,height:0,text:`(no outline recorded for this page)`,assets:[],svgs:[],fonts:[]},{urls:i,sliceH:a}=await le(P,r.width),s=ae(r,i,a);for(let i=1;i<=de;i++){B(i),L(`write`),H(0);let{text:a,tokens:c}=await z(o,u,s,e=>H(e.length),t.signal),l=se(a);if(!l.some(e=>e.path===`index.html`))throw Error(e(`模型没有按要求交回 index.html，换一个模型再试试。`));L(`shot`),await Ce(l,r,i===1);let d=await x({t:`ai-shot`,url:_e(b,`/__captae/project/index.html`),width:r.width});if(t.signal.aborted)break;let f=await ue(P,d,r.width),p={n:i,files:l,shot:d,diff:f.diff,regions:f.regions,tokens:c};if(n.push(p),W([...n]),f.diff<=fe||i===de)break;s=oe(s,p,(await le(f.marked,r.width)).urls,r)}await Te(n,r),L(`done`)}catch(r){let i=t.signal.aborted;n.length&&await Te(n,null).catch(()=>void 0),L(i?`stopped`:`err`),i||Y(r.message||e(`没复刻成`))}finally{X.current=null}},Te=async(e,t)=>{if(!e.length)return;let n=e.reduce((e,t)=>t.diff<e.diff?t:e);if(q(n.n),n.n!==e[e.length-1].n&&b){let e=t??(Z?.outline?await ge(b,`/__captae/${Z.outline}`):null);e&&await Ce(n.files,e,!1)}},Ee=()=>X.current?.abort(),$=U.find(e=>e.n===G)??U[U.length-1],De=U.reduce((e,t)=>e+t.tokens,0),Oe=(0,A.useMemo)(()=>{if(I===`idle`)return[];let t=e=>e?`done`:I===`err`?`err`:`todo`,n=[{label:e(`读录下的网页`),s:I===`read`?`now`:I===`err`&&!U.length&&R===0?`err`:`done`}],r=I===`done`||I===`stopped`||I===`err`,i=r?U.length:Math.max(R,1);for(let a=1;a<=i;a++){let i=U.find(e=>e.n===a),o=!r&&a===R;n.push({label:e(`第 {n} 轮：写工程`,{n:a}),s:i||o&&I===`shot`?`done`:o?I===`write`?`now`:`todo`:t(i),sub:o&&I===`write`?e(`已写 {n} 个字`,{n:V}):void 0}),n.push({label:e(`第 {n} 轮：截图对照`,{n:a}),s:i?`done`:o&&I===`shot`?`now`:t(i),sub:i?e(`和原网页差 {pct}`,{pct:me(i.diff)}):void 0})}return n},[I,R,U,V]),ke=I===`read`?e(`正在读录下的网页…`):I===`write`?e(`第 {n} 轮：模型在写工程…`,{n:R}):I===`shot`?e(`第 {n} 轮：截图和原网页对照…`,{n:R}):``,Ae=(0,A.useRef)(null),je=(0,A.useRef)(null),Me=(0,A.useRef)(!1),Ne=e=>t=>{if(Me.current)return void(Me.current=!1);let n=t.currentTarget,r=e===`l`?je.current:Ae.current;if(!r)return;let i=n.scrollTop/Math.max(1,n.scrollHeight-n.clientHeight);Me.current=!0,r.scrollTop=i*(r.scrollHeight-r.clientHeight)};if(i)return(0,j.jsx)(`div`,{className:`ai ai-center`,"aria-busy":`true`});if(n)return(0,j.jsx)(`div`,{className:`ai ai-center`,children:(0,j.jsx)(d,{icon:n===`nosites`?S:(0,j.jsx)(v,{size:36}),title:e(n===`magpie`?`没找到 magpie`:n===`app`?`Captae 没有打开`:`素材库里还没有复刻的网站`),text:e(n===`magpie`?`用 AI 复刻要经过这台电脑上 magpie 的模型网关。打开 magpie 后再试。`:n===`app`?`复刻的网站在 Captae 的素材库里，打开 Captae 后再试。`:`先在网页上点右键「复刻整站…」，录好以后再来。`),action:(0,j.jsx)(E,{variant:`secondary`,size:`sm`,icon:(0,j.jsx)(_,{icon:T,size:14}),onClick:be,children:e(`再检查一次`)})})});let Pe=p.find(e=>e.id===g),Fe=!!Pe?.project||U.length>0;return(0,j.jsxs)(`div`,{className:`ai`,children:[(0,j.jsxs)(`header`,{className:`ai-head`,children:[(0,j.jsx)(v,{size:22}),(0,j.jsx)(`h1`,{children:e(`用 AI 复刻成可改的工程`)}),(0,j.jsx)(`span`,{className:`ai-via`,children:e(`经这台电脑上的 magpie`)})]}),(0,j.jsxs)(`section`,{className:`ai-pick`,"aria-label":e(`复刻什么`),children:[(0,j.jsx)(M,{label:e(`复刻过的网站`),disabled:Q,value:g==null?null:String(g),onChange:e=>y(Number(e)),options:p.map(e=>({value:String(e.id),label:e.title,description:`${new URL(e.url).host} · ${e.when}`}))}),(0,j.jsx)(M,{label:e(`哪一页`),disabled:Q||xe.length<2,value:String(te),onChange:e=>ne(Number(e)),options:xe.map((e,t)=>({value:String(t),label:e.title||e.url,description:new URL(e.url).pathname}))}),(0,j.jsx)(M,{label:e(`模型`),disabled:Q,value:u,onChange:Se,options:c.map(e=>({value:e.id,label:e.name,description:e.id}))}),(0,j.jsx)(`div`,{className:`ai-go`,children:Q?(0,j.jsx)(E,{variant:`secondary`,icon:(0,j.jsx)(_,{icon:w,size:15}),onClick:Ee,children:e(`停止`)}):(0,j.jsx)(E,{className:`cp-pill`,disabled:!Z||!P||!u,icon:(0,j.jsx)(_,{icon:C,size:15}),onClick:we,children:U.length?e(`重新复刻`):e(`开始`)})}),(0,j.jsxs)(`p`,{className:`ai-note`,children:[e(`网页的截图和文字会发给 magpie 里选的模型，用的是 magpie 里的额度。写好以后截图和原网页对照，差得多就再改，最多 {n} 轮。`,{n:de}),Z&&!Z.outline&&(0,j.jsxs)(j.Fragment,{children:[` `,e(`这一页是旧版录的，没有网页大纲，只能照截图写，会差一些。`)]}),Fe&&!Q&&(0,j.jsxs)(j.Fragment,{children:[` `,e(`这个网站已经有 AI 复刻的工程，开始以后旧的会整个移到{trash}。`,{trash:e(ye)})]})]})]}),I!==`idle`&&(0,j.jsxs)(`section`,{className:`ai-run`,"aria-live":`polite`,children:[(0,j.jsxs)(`div`,{className:`ai-status`,children:[Q?(0,j.jsx)(re,{phases:[ke],phase:0,variant:`plain`,size:`sm`}):(0,j.jsx)(`span`,{className:`ai-result`,"data-tone":I===`err`?`err`:I===`stopped`?`warn`:`ok`,children:I===`done`&&$?e(`好了：第 {n} 轮和原网页最接近，差 {pct}。`,{n:$.n,pct:me($.diff)}):I===`stopped`?$?e(`停下了，留下了第 {n} 轮（差 {pct}）。`,{n:$.n,pct:me($.diff)}):e(`停下了，还没有写出工程。`):J}),De>0&&(0,j.jsx)(`span`,{className:`ai-tokens`,children:e(`已用 {n} token`,{n:he(De)})}),(0,j.jsx)(`span`,{className:`ai-actions`,children:$&&!Q&&(0,j.jsxs)(j.Fragment,{children:[(0,j.jsx)(E,{variant:`secondary`,size:`sm`,icon:(0,j.jsx)(_,{icon:D,size:14}),onClick:()=>x({t:`open`,target:{asset:g}}).catch(()=>void 0),children:e(`在 Captae 里查看`)}),(0,j.jsx)(E,{size:`sm`,className:`cp-pill`,icon:(0,j.jsx)(_,{icon:O,size:14}),onClick:()=>b&&window.open(_e(b,`/__captae/project/`),`_blank`,`noopener`),children:e(`打开工程`)})]})})]}),(0,j.jsx)(m,{steps:Oe})]}),(0,j.jsxs)(`section`,{className:`ai-compare`,children:[(0,j.jsxs)(`figure`,{children:[(0,j.jsxs)(`figcaption`,{children:[e(`原网页`),Pe&&(0,j.jsx)(`span`,{children:new URL(Z?.url||Pe.url).host})]}),(0,j.jsx)(`div`,{className:`ai-shot`,ref:Ae,onScroll:Ne(`l`),children:P&&(0,j.jsx)(`img`,{src:P,alt:e(`原网页的整页截图`)})})]}),(0,j.jsxs)(`figure`,{children:[(0,j.jsxs)(`figcaption`,{children:[e(`AI 复刻的`),$&&(0,j.jsx)(`span`,{children:e(`第 {n} 轮 · 差 {pct}`,{n:$.n,pct:me($.diff)})})]}),(0,j.jsx)(`div`,{className:`ai-shot`,ref:je,onScroll:Ne(`r`),children:$?(0,j.jsx)(`img`,{src:$.shot,alt:e(`AI 复刻的工程的整页截图`)}):(0,j.jsx)(`div`,{className:`ai-empty`,children:Q?(0,j.jsx)(re,{phases:[ke],phase:0,size:`sm`}):e(`点「开始」以后，这里显示 AI 写出来的样子。`)})})]})]})]})}h(Object.assign({"../../i18n/locales/de/common.json":()=>c(()=>import(`./i18n/de-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/de/popup.json":()=>c(()=>import(`./i18n/de-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/en/common.json":()=>c(()=>import(`./i18n/en-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/en/popup.json":()=>c(()=>import(`./i18n/en-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/es/common.json":()=>c(()=>import(`./i18n/es-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/es/popup.json":()=>c(()=>import(`./i18n/es-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/fr/common.json":()=>c(()=>import(`./i18n/fr-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/fr/popup.json":()=>c(()=>import(`./i18n/fr-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ja/common.json":()=>c(()=>import(`./i18n/ja-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ja/popup.json":()=>c(()=>import(`./i18n/ja-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ko/common.json":()=>c(()=>import(`./i18n/ko-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ko/popup.json":()=>c(()=>import(`./i18n/ko-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/zh-TW/common.json":()=>c(()=>import(`./i18n/zh-TW-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/zh-TW/popup.json":()=>c(()=>import(`./i18n/zh-TW-popup.js`).then(e=>e.default),[],import.meta.url)}));async function xe(){let e=y?await x({t:`lang`}).catch(()=>null):new URLSearchParams(location.search).get(`lang`)||`zh-CN`;await n(o(e)??o(navigator.language)??`en`)}t(y?`system`:b()),u().then(xe).catch(e=>console.error(e)).finally(()=>(0,k.createRoot)(document.getElementById(`root`)).render((0,j.jsx)(A.StrictMode,{children:(0,j.jsx)(be,{})})));