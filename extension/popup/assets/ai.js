import{A as e,C as t,D as n,E as r,M as i,O as a,S as o,T as s,_ as c,b as l,f as u,g as d,i as f,j as p,m,p as h,r as g,t as _,v,w as y,x as b}from"./parts.js";import{a as x,i as ee,n as S,r as C,t as w}from"./button.js";var T=[[`path`,{d:`M13.6656 6.49446H16C18.8284 6.49446 20.2426 6.49446 21.1213 7.37314C22 8.25182 22 9.66603 22 12.4945V14.5C22 17.3284 22 18.7426 21.1213 19.6213C20.2426 20.5 18.8284 20.5 16 20.5H8C5.17157 20.5 3.75736 20.5 2.87868 19.6213C2 18.7426 2 17.3284 2 14.5V8.99183C2 6.65409 2 5.48521 2.61604 4.67881C2.7778 4.46706 2.96706 4.2778 3.17881 4.11604C3.98521 3.5 5.15409 3.5 7.49183 3.5C8.16633 3.5 8.50358 3.5 8.81392 3.60442C8.8976 3.63257 8.97932 3.66623 9.05854 3.70518C9.35239 3.84965 9.59179 4.08719 10.0706 4.56227L10.8483 5.33389C11.4254 5.9066 11.714 6.19295 12.08 6.3437C12.446 6.49446 12.8525 6.49446 13.6656 6.49446Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],E=[[`path`,{d:`M20.302 4.25276C21.5 5.6554 21.5 7.77027 21.5 12C21.5 16.2297 21.5 18.3446 20.302 19.7472C20.1319 19.9464 19.9464 20.1319 19.7472 20.302C18.3446 21.5 16.2297 21.5 12 21.5C7.77027 21.5 5.6554 21.5 4.25276 20.302C4.05358 20.1319 3.86808 19.9464 3.69797 19.7472C2.5 18.3446 2.5 16.2297 2.5 12C2.5 7.77027 2.5 5.6554 3.69797 4.25276C3.86808 4.05358 4.05358 3.86808 4.25276 3.69797C5.6554 2.5 7.77027 2.5 12 2.5C16.2297 2.5 18.3446 2.5 19.7472 3.69797C19.9464 3.86808 20.1319 4.05358 20.302 4.25276Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M15 9L8 16`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M10 8.11274C10 8.11274 14.8288 7.70569 15.5615 8.43847C16.2943 9.17125 15.8872 14 15.8872 14`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}]],D=e(),O=i(p(),1),k=m();function A({options:e,value:t,defaultValue:n=null,onChange:r,placeholder:i=`Choose…`,label:a,hint:o,error:s,optional:c=!1,size:l=`md`,disabled:u=!1,name:d,required:f,id:p,className:m,"aria-label":g,ref:_}){let v=(0,O.useId)(),y=p??`${v}-trigger`,b=`${v}-list`,x=`${v}-label`,ee=`${v}-message`,S=e=>`${v}-option-${e}`,[C,w]=(0,O.useState)(n),T=t===void 0?C:t,E=e.find(e=>e.value===T)??null,[D,A]=(0,O.useState)(!1),[M,N]=(0,O.useState)(-1),[P,F]=(0,O.useState)(null),[I,ae]=(0,O.useState)(null),L=(0,O.useRef)(null),R=(0,O.useRef)(null),z=(0,O.useRef)({text:``,at:0}),B=!!s,V=j(s)?s:j(o)?o:null,H=te.includes(l)?l:`md`,U=t=>t>=0&&t<e.length&&!e[t].disabled,oe=()=>e.findIndex(e=>!e.disabled),se=()=>{for(let t=e.length-1;t>=0;t--)if(!e[t].disabled)return t;return-1},ce=(t,n)=>{for(let r=t+n;r>=0&&r<e.length;r+=n)if(!e[r].disabled)return r;return t},le=t=>{if(u||!e.length)return;let n=e.findIndex(e=>e.value===T);N(t??(U(n)?n:oe())),A(!0)},W=(e=!0)=>{A(!1),ae(null),F(null),e&&L.current?.focus({preventScroll:!0})},G=n=>{if(!U(n))return;let i=e[n];t===void 0&&w(i.value),i.value!==T&&r?.(i.value,i),W()},K=()=>{let e=L.current;if(!e)return;let t=e.getBoundingClientRect(),n=window.innerHeight-t.bottom-4-8,r=t.top-4-8,i=Math.min(R.current?.scrollHeight??280,288),a=n<Math.min(i,160)&&r>n,o=Math.max(t.width,180),s=Math.min(Math.max(8,t.left),window.innerWidth-o-8);F({top:a?t.top-4:t.bottom+4,left:s,width:o,maxHeight:Math.max(120,Math.min(288,a?r:n)),up:a})};(0,O.useLayoutEffect)(()=>{if(!D)return;let e=R.current;e&&h(e),K();let t=()=>K();return window.addEventListener(`resize`,t),window.addEventListener(`scroll`,t,!0),()=>{window.removeEventListener(`resize`,t),window.removeEventListener(`scroll`,t,!0),e&&`hidePopover`in e&&e.matches(`:popover-open`)&&e.hidePopover()}},[D]),(0,O.useEffect)(()=>{if(!D)return;let e=e=>{let t=e.target;L.current?.contains(t)||R.current?.contains(t)||W(!1)};return document.addEventListener(`pointerdown`,e,!0),()=>document.removeEventListener(`pointerdown`,e,!0)},[D]),(0,O.useLayoutEffect)(()=>{if(!D||M<0)return;let e=R.current?.querySelector(`[data-index="${M}"]`);e&&(ae({top:e.offsetTop,height:e.offsetHeight}),e.scrollIntoView({block:`nearest`}))},[M,D,P]);let q=t=>{let n=Date.now();z.current.text=n-z.current.at>700?t:z.current.text+t,z.current.at=n;let r=z.current.text.toLowerCase(),i=D?M:e.findIndex(e=>e.value===T),a=[...e.keys()].map(t=>(t+i+ +(r.length===1)+e.length)%e.length).find(t=>U(t)&&e[t].label.toLowerCase().startsWith(r));a!==void 0&&(D?N(a):G(a))};return(0,k.jsxs)(`div`,{className:[`ui-sel`,m].filter(Boolean).join(` `),"data-size":H,"data-open":D||void 0,"data-invalid":B||void 0,"data-disabled":u||void 0,children:[(0,k.jsx)(`style`,{href:`ui-select`,precedence:`default`,children:ie}),a!=null&&(0,k.jsxs)(`div`,{className:`ui-sel__head`,children:[(0,k.jsx)(`label`,{className:`ui-sel__label`,id:x,htmlFor:y,children:a}),c&&(0,k.jsx)(`span`,{className:`ui-sel__optional`,children:`Optional`})]}),(0,k.jsxs)(`button`,{ref:e=>{L.current=e,typeof _==`function`?_(e):_&&(_.current=e)},id:y,type:`button`,className:`ui-sel__trigger`,role:`combobox`,"aria-haspopup":`listbox`,"aria-expanded":D,"aria-controls":b,"aria-activedescendant":D&&M>=0?S(M):void 0,"aria-label":g,"aria-labelledby":g||a==null?void 0:`${x} ${y}`,"aria-describedby":V?ee:void 0,"aria-invalid":B||void 0,"aria-required":f||void 0,disabled:u,onClick:()=>D?W():le(),onKeyDown:e=>{if(!u){if(!D)e.key===`ArrowDown`||e.key===`ArrowUp`||e.key===`Enter`||e.key===` `?(e.preventDefault(),le()):e.key.length!==1||e.metaKey||e.ctrlKey||e.altKey||q(e.key);else switch(e.key){case`ArrowDown`:e.preventDefault(),N(e=>ce(e,1));break;case`ArrowUp`:e.preventDefault(),N(e=>ce(e,-1));break;case`Home`:case`PageUp`:e.preventDefault(),N(oe());break;case`End`:case`PageDown`:e.preventDefault(),N(se());break;case`Enter`:case` `:e.preventDefault(),e.key===` `&&Date.now()-z.current.at<700?q(` `):G(M);break;case`Escape`:e.preventDefault(),W();break;case`Tab`:W(!1);break;default:e.key.length!==1||e.metaKey||e.ctrlKey||e.altKey||q(e.key)}}},children:[E?.icon&&(0,k.jsx)(`span`,{className:`ui-sel__icon`,"aria-hidden":`true`,children:E.icon}),(0,k.jsx)(`span`,{className:`ui-sel__value`,"data-empty":E?void 0:``,title:E?.label,children:E?E.label:i}),(0,k.jsx)(`span`,{className:`ui-sel__chevron`,"aria-hidden":`true`,children:(0,k.jsx)(ne,{})})]}),d&&(0,k.jsx)(`input`,{type:`hidden`,name:d,value:T??``}),D&&(0,k.jsxs)(`div`,{ref:R,id:b,className:`ui-sel__list`,role:`listbox`,"aria-labelledby":a==null?void 0:x,"aria-label":a==null?g??i:void 0,popover:`manual`,"data-up":P?.up||void 0,style:P?{top:P.up?void 0:P.top,bottom:P.up?window.innerHeight-P.top:void 0,left:P.left,width:P.width,maxHeight:P.maxHeight}:void 0,onPointerLeave:()=>N(-1),children:[I&&(0,k.jsx)(`span`,{className:`ui-sel__glow`,"aria-hidden":`true`,style:{transform:`translateY(${I.top}px)`,height:I.height}}),e.map((e,t)=>(0,k.jsxs)(`div`,{id:S(t),className:`ui-sel__option`,role:`option`,"data-index":t,"aria-selected":e.value===T,"aria-disabled":e.disabled||void 0,"data-active":t===M||void 0,onPointerMove:()=>e.disabled||t===M||N(t),onPointerDown:e=>e.preventDefault(),onClick:()=>G(t),children:[e.icon&&(0,k.jsx)(`span`,{className:`ui-sel__icon`,"aria-hidden":`true`,children:e.icon}),(0,k.jsxs)(`span`,{className:`ui-sel__text`,children:[(0,k.jsx)(`span`,{className:`ui-sel__option-label`,children:e.label}),e.description&&(0,k.jsx)(`span`,{className:`ui-sel__option-hint`,children:e.description})]}),(0,k.jsx)(`span`,{className:`ui-sel__check`,"aria-hidden":`true`,children:e.value===T&&(0,k.jsx)(re,{})})]},e.value))]}),V&&(0,k.jsx)(`p`,{className:`ui-sel__message`,id:ee,"aria-live":j(s)?`polite`:void 0,children:V},j(s)?`error`:`hint`)]})}var te=[`sm`,`md`,`lg`],j=e=>e!=null&&typeof e!=`boolean`&&e!==``;function ne(){return(0,k.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`14`,height:`14`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.8`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,k.jsx)(`path`,{d:`m7 10 5 5 5-5`})})}function re(){return(0,k.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`14`,height:`14`,fill:`none`,stroke:`currentColor`,strokeWidth:`2`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,k.jsx)(`path`,{className:`ui-sel__tick`,d:`M5 12.5 9.5 17 19 7`,pathLength:1})})}var ie=`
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
`,M=[`Thinking`,`Searching the web`,`Reading sources`,`Writing response`],N=Array.from({length:8},(e,t)=>t),P=e=>{if(e<60)return`${e}s`;let t=Math.floor(e/60);if(t<60)return`${t}m ${e%60}s`;let n=Math.floor(t/60);return n<24?`${n}h ${String(t%60).padStart(2,`0`)}m`:`${Math.floor(n/24)}d ${n%24}h`};function F({phases:e=M,interval:t=2200,phase:n,loop:r=!1,done:i=!1,doneLabel:a=e=>`Thought for ${P(e)}`,size:o=`md`,variant:s=`pill`,className:c}){let l=Array.isArray(e)?e.map(e=>String(e??``)):[],u=l.length?l:M.slice(0,1),d=Number.isFinite(t)&&t>0?Math.max(t,200):2200,[f,p]=(0,O.useState)(0),[m,h]=(0,O.useState)(()=>Date.now()),[g,_]=(0,O.useState)(null),v=g??Math.max(1,Math.round((Date.now()-m)/1e3));i&&g===null&&_(v),!i&&g!==null&&(_(null),h(Date.now()),p(0)),(0,O.useEffect)(()=>{if(i||n!==void 0&&Number.isFinite(n)||u.length<2)return;let e=window.setInterval(()=>{p(e=>e+1<u.length?e+1:r?0:e)},d);return()=>window.clearInterval(e)},[i,n,u.length,d,r]);let y=Math.min(Math.max(n!==void 0&&Number.isFinite(n)?Math.floor(n):f,0),Math.max(u.length-1,0)),b=String((i?typeof a==`function`?a(v):a:u[y])??``),[x,ee]=(0,O.useState)({key:0,text:b}),[S,C]=(0,O.useState)(null);b!==x.text&&(C(x),ee({key:x.key+1,text:b}));let w=(0,O.useRef)(null),T=(0,O.useRef)(null),E=(0,O.useRef)(null),D=(0,O.useRef)(!1),A=(0,O.useRef)(()=>{});return A.current=()=>{let e=w.current,t=T.current,n=E.current;if(!e||!t||!n)return;let r=n.scrollWidth+1,i=e.parentElement,a={width:t.style.width,transition:t.style.transition};t.style.transition=`none`,t.style.width=`${r}px`;let o=i?getComputedStyle(i):null,s=i&&o?i.clientWidth-parseFloat(o.paddingLeft)-parseFloat(o.paddingRight):0,c=i?Math.floor(s-(e.offsetWidth-t.offsetWidth)):r;t.style.width=a.width,t.getBoundingClientRect(),t.style.transition=a.transition;let l=c>0&&r>c;e.toggleAttribute(`data-cut`,l),t.style.width=`${l?c:r}px`},(0,O.useLayoutEffect)(()=>{let e=T.current;e&&(D.current||(e.style.transition=`none`),A.current(),D.current||=(e.getBoundingClientRect(),e.style.transition=``,!0))},[x.key]),(0,O.useEffect)(()=>{let e=w.current?.parentElement;if(!e||typeof ResizeObserver>`u`)return;let t=new ResizeObserver(()=>A.current());return t.observe(e),()=>t.disconnect()},[]),(0,k.jsxs)(`span`,{ref:w,className:[`ui-tl`,c].filter(Boolean).join(` `),"data-size":o,"data-variant":s,"data-done":i||void 0,role:`status`,"aria-live":`polite`,children:[(0,k.jsx)(`style`,{href:`ui-thinking-loader`,precedence:`default`,children:I}),(0,k.jsxs)(`span`,{className:`ui-tl__icon`,"aria-hidden":`true`,children:[(0,k.jsx)(`svg`,{className:`ui-tl__spinner`,viewBox:`0 0 16 16`,children:N.map(e=>(0,k.jsx)(`line`,{x1:`8`,y1:`1.75`,x2:`8`,y2:`4.75`,transform:`rotate(${e*45} 8 8)`,style:{animationDelay:`${(e-8)*100}ms`}},e))}),(0,k.jsx)(`svg`,{className:`ui-tl__check`,viewBox:`0 0 16 16`,children:(0,k.jsx)(`path`,{d:`M3.5 8.4 6.6 11.3 12.5 4.9`,pathLength:1})})]}),(0,k.jsxs)(`span`,{ref:T,className:`ui-tl__text`,children:[S&&(0,k.jsx)(`span`,{className:`ui-tl__label ui-tl__label--out`,"aria-hidden":`true`,dir:`auto`,onAnimationEnd:()=>C(null),children:S.text},S.key),(0,k.jsx)(`span`,{ref:E,className:[`ui-tl__label`,x.key>0&&`ui-tl__label--in`,!i&&`ui-tl__shine`].filter(Boolean).join(` `),"data-text":x.text,title:x.text,dir:`auto`,children:x.text},x.key)]})]})}var I=`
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
`;async function ae(e,t){let n=await fetch(`${e}/v1/models`,{signal:t});if(!n.ok)throw Error(`HTTP ${n.status}`);return((await n.json()).data??[]).filter(e=>!e.modalities?.input||e.modalities.input.includes(`image`)).map(e=>({id:e.id,name:e.display_name||e.id}))}async function L(e,t,n,r,i){let a=await fetch(`${e}/v1/chat/completions`,{method:`POST`,headers:{"Content-Type":`application/json`},body:JSON.stringify({model:t,messages:n,stream:!0,stream_options:{include_usage:!0},max_tokens:32e3,temperature:.2}),signal:i});if(!a.ok||!a.body){let e=await a.text().catch(()=>``),t=e.slice(0,300);try{t=JSON.parse(e).error?.message||t}catch{}throw Object.assign(Error(t||`HTTP ${a.status}`),{status:a.status})}let o=a.body.getReader(),s=new TextDecoder,c=``,l=``,u=0;for(;;){let{value:e,done:t}=await o.read();if(t)break;c+=s.decode(e,{stream:!0});let n;for(;(n=c.indexOf(`
`))>=0;){let e=c.slice(0,n).trim();if(c=c.slice(n+1),!e.startsWith(`data:`))continue;let t=e.slice(5).trim();if(t!==`[DONE]`)try{let e=JSON.parse(t),n=e.choices?.[0]?.delta?.content;if(typeof n==`string`&&n&&(l+=n,r(l)),e.usage&&(u=(e.usage.prompt_tokens||0)+(e.usage.completion_tokens||0)),e.error)throw Error(e.error.message||String(e.error))}catch(e){if(e instanceof SyntaxError)continue;throw e}}}return{text:l,tokens:u}}var R=`<<<FILE `,z=`<<<END FILE>>>`,B=`You rebuild an existing web page as a clean, editable static project that a person will keep working on.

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
${R}index.html>>>
...file content...
${z}
${R}styles.css>>>
...file content...
${z}`,V=18e4;function H(e,t){let n=e.fonts.filter(e=>e.file).map(e=>`- "${e.family}" weight ${e.weight} style ${e.style}: ${e.file}`),r=[...e.assets.filter(e=>!e.name.startsWith(`assets/f`)).map(e=>`- ${e.name} (from ${e.url.slice(0,160)})`),...e.svgs.map(e=>`- ${e.name} (an inline SVG from the page)`)],i=e.text.length>V?e.text.slice(0,V)+`
… (outline cut)`:e.text;return[`Page: ${e.title} (${e.url})`,`Viewport width: ${e.width} CSS px. Page height: ${e.height} CSS px. Each screenshot covers about ${t} CSS px of the page.`,``,`Fonts:`,n.length?n.join(`
`):`- (none recorded: use system fonts that look closest)`,``,`Assets you may reference:`,r.length?r.join(`
`):`- (none)`,``,`Outline:`,i].join(`
`)}var U=e=>({type:`image_url`,image_url:{url:e}});function oe(e,t,n){return[{role:`system`,content:B},{role:`user`,content:[{type:`text`,text:H(e,n)+`

Screenshots of the original page follow, top to bottom.`},...t.map(U)]}]}function se(e,t,n,r){let i=t.regions.slice(0,8).map(([e,t])=>`y ${Math.round(e)}–${Math.round(t)} px`).join(`, `);return[...e,{role:`assistant`,content:t.files.map(e=>`${R}${e.path}>>>\n${e.text}\n${z}`).join(`
`)},{role:`user`,content:[{type:`text`,text:`Your version rendered at ${r.width} px wide differs from the original on ${(t.diff*100).toFixed(1)}% of the page`+(i?`, most around ${i}`:``)+`. The screenshots below show your version, top to bottom, with the differing areas boxed in red. Compare them with the original screenshots above and fix the differences: missing or extra sections, wrong sizes, spacing, colors, fonts, images. Output all files again in full, in the same format.`},...n.map(U)]}]}function ce(e){let t=[],n=0;for(;;){let r=e.indexOf(R,n);if(r<0)break;let i=e.indexOf(`>>>`,r+8);if(i<0)break;let a=e.slice(r+8,i).trim(),o=e.indexOf(z,i+3),s=e.slice(i+3,o<0?e.length:o).replace(/^\r?\n/,``).replace(/\r?\n$/,``);if((/^[\w-]+\.(html|css|js)$/.test(a)||/^assets\/[\w./-]+$/.test(a))&&t.push({path:a,text:s}),o<0)break;n=o+14}return t}function le(e,t){let n=e.map(e=>e.text).join(`
`);return t.assets.filter(e=>n.includes(e.name)).map(e=>({url:e.url,to:e.name}))}function W(e,t){let n=e.map(e=>e.text).join(`
`);return t.svgs.filter(e=>n.includes(e.name)).map(e=>({path:e.name,text:e.svg}))}var G=e=>new Promise((t,n)=>{let r=new Image;r.onload=()=>t(r),r.onerror=()=>n(Error(`image`)),r.src=e});async function K(e,t,n=6,r=1600){let i=await G(e),a=i.naturalWidth/t,o=i.naturalHeight/a,s=Math.min(n,Math.max(1,Math.ceil(o/r))),c=o/s,l=Math.min(1280,t),u=l/t,d=[];for(let e=0;e<s;e++){let t=document.createElement(`canvas`);t.width=l,t.height=Math.round(c*u),t.getContext(`2d`).drawImage(i,0,e*c*a,i.naturalWidth,c*a,0,0,t.width,t.height),d.push(t.toDataURL(`image/jpeg`,.82))}return{urls:d,sliceH:Math.round(c)}}var q=320,J=8;async function ue(e,t,n){let[r,i]=await Promise.all([G(e),G(t)]),a=Math.round(r.naturalHeight*q/r.naturalWidth),o=Math.round(i.naturalHeight*q/i.naturalWidth),s=Math.max(a,o),c=(e,t)=>{let n=document.createElement(`canvas`);n.width=q,n.height=s;let r=n.getContext(`2d`,{willReadFrequently:!0});return r.fillStyle=`#808080`,r.fillRect(0,0,q,s),r.drawImage(e,0,0,q,t),r.getImageData(0,0,q,s).data},l=c(r,a),u=c(i,o),d=q/J,f=Math.ceil(s/J),p=0,m=Array(f).fill(0);for(let e=0;e<f;e++)for(let t=0;t<d;t++){let n=0,r=0;for(let i=e*J;i<Math.min(s,e*J+J);i++)for(let e=t*J;e<t*J+J;e++){let t=(i*q+e)*4;n+=Math.abs(l[t]-u[t])+Math.abs(l[t+1]-u[t+1])+Math.abs(l[t+2]-u[t+2]),r++}(e*J>=Math.min(a,o)||n/r/3>28)&&(p++,m[e]++)}let h=n/q,g=[],_=-1;for(let e=0;e<=f;e++){let t=e<f&&m[e]>d/4;t&&_<0&&(_=e),!t&&_>=0&&(g.push([_*J*h,e*J*h]),_=-1)}g.sort((e,t)=>t[1]-t[0]-(e[1]-e[0]));let v=document.createElement(`canvas`);v.width=i.naturalWidth,v.height=i.naturalHeight;let y=v.getContext(`2d`);y.drawImage(i,0,0);let b=i.naturalWidth/n;y.strokeStyle=`rgba(230, 30, 30, 0.9)`,y.lineWidth=Math.max(2,3*b);for(let[e,t]of g)y.strokeRect(y.lineWidth,e*b,v.width-2*y.lineWidth,Math.min(v.height,t*b)-e*b);return{diff:p/(d*f),regions:g,marked:v.toDataURL(`image/jpeg`,.85)}}var de=3,fe=.03,pe=`captae:aiModel`,Y=e=>`${y(e*100,1)}%`,me=e=>e>=1e3?`${Math.round(e/1e3)}k`:String(e),X=(e,t,n)=>fetch(`${e.base}${t}`,{headers:{"x-captae-token":e.token},signal:n}),he=async(e,t,n)=>{let r=await X(e,t,n);if(!r.ok)throw Error(`HTTP ${r.status}`);return r.json()},ge=(e,t)=>`${e.base}/__captae/enter?${new URLSearchParams({t:e.token,to:t})}`;async function _e(e,t,n){let r=await X(e,t,n);if(!r.ok)throw Error(`HTTP ${r.status}`);return URL.createObjectURL(await r.blob())}var ve=/Mac/.test(navigator.platform)?t(`废纸篓`):/Win/.test(navigator.platform)?t(`回收站`):t(`回收站§GNOME、KDE 里的叫法（英文是 Trash）`);function ye(){let e=(0,O.useMemo)(()=>new URLSearchParams(location.search),[]),[t,n]=(0,O.useState)(null),[r,i]=(0,O.useState)(!0),[o,s]=(0,O.useState)(``),[l,d]=(0,O.useState)([]),[p,m]=(0,O.useState)(()=>localStorage.getItem(pe)||``),[h,v]=(0,O.useState)([]),[y,b]=(0,O.useState)(Number(e.get(`asset`))||null),[D,te]=(0,O.useState)(null),[j,ne]=(0,O.useState)(null),[re,ie]=(0,O.useState)(0),[M,N]=(0,O.useState)(``),[P,I]=(0,O.useState)(`idle`),[R,z]=(0,O.useState)(0),[B,V]=(0,O.useState)(0),[H,U]=(0,O.useState)([]),[G,q]=(0,O.useState)(null),[J,X]=(0,O.useState)(``),ye=(0,O.useRef)(null),be=(0,O.useCallback)(async()=>{i(!0),n(null);try{let e=await c({t:`magpie`}).catch(()=>null);if(!e)return n(`magpie`);let t=await ae(e.url).catch(()=>null);if(!t||!t.length)return n(`magpie`);s(e.url),d(t),m(e=>t.some(t=>t.id===e)?e:t[0].id);let r=await c({t:`web-sites`}).catch(()=>null);if(!r)return n(`app`);if(!r.length)return n(`nosites`);v(r),b(e=>e&&r.some(t=>t.id===e)?e:r[0].id)}finally{i(!1)}},[]);(0,O.useEffect)(()=>{be()},[be]),(0,O.useEffect)(()=>{if(y==null)return;let e=!0;return ne(null),N(``),ie(0),c({t:`site-base`,id:y}).then(async t=>{let n={base:t.base,token:t.token},r=await he(n,`/__captae/manifest`);e&&(te(n),ne(r))}).catch(t=>e&&X(t.message)),()=>{e=!1}},[y]);let xe=j?.pages.filter(e=>e.shot)??[],Z=xe[re];(0,O.useEffect)(()=>{if(!D||!Z)return;let e=!0,t=``;return _e(D,`/__captae/${Z.shot}`).then(n=>{t=n,e&&N(n)}).catch(()=>void 0),()=>{e=!1,t&&URL.revokeObjectURL(t)}},[D,Z]);let Se=e=>{m(e),localStorage.setItem(pe,e)},Q=P===`read`||P===`write`||P===`shot`,Ce=async(e,t,n)=>{let r=await c({t:`site-project`,id:y,fresh:n,clear:!n,files:[...e,...W(e,t)],copies:le(e,t)});return v(e=>e.map(e=>e.id===y?{...e,project:!0}:e)),r},we=async()=>{if(!Z||y==null||!D)return;let e=new AbortController;ye.current=e,X(``),U([]),q(null),z(0),I(`read`);let t=[];try{let n=Z.outline?await he(D,`/__captae/${Z.outline}`,e.signal):{url:Z.url,title:Z.title,width:1280,height:0,text:`(no outline recorded for this page)`,assets:[],svgs:[],fonts:[]},{urls:r,sliceH:i}=await K(M,n.width),s=oe(n,r,i);for(let r=1;r<=de;r++){z(r),I(`write`),V(0);let{text:i,tokens:l}=await L(o,p,s,e=>V(e.length),e.signal),u=ce(i);if(!u.some(e=>e.path===`index.html`))throw Error(a(`模型没有按要求交回 index.html，换一个模型再试试。`));I(`shot`),await Ce(u,n,r===1);let d=await c({t:`ai-shot`,url:ge(D,`/__captae/project/index.html`),width:n.width});if(e.signal.aborted)break;let f=await ue(M,d,n.width),m={n:r,files:u,shot:d,diff:f.diff,regions:f.regions,tokens:l};if(t.push(m),U([...t]),f.diff<=fe||r===de)break;s=se(s,m,(await K(f.marked,n.width)).urls,n)}await Te(t,n),I(`done`)}catch(n){let r=e.signal.aborted;t.length&&await Te(t,null).catch(()=>void 0),I(r?`stopped`:`err`),r||X(n.message||a(`没复刻成`))}finally{ye.current=null}},Te=async(e,t)=>{if(!e.length)return;let n=e.reduce((e,t)=>t.diff<e.diff?t:e);if(q(n.n),n.n!==e[e.length-1].n&&D){let e=t??(Z?.outline?await he(D,`/__captae/${Z.outline}`):null);e&&await Ce(n.files,e,!1)}},Ee=()=>ye.current?.abort(),$=H.find(e=>e.n===G)??H[H.length-1],De=H.reduce((e,t)=>e+t.tokens,0),Oe=(0,O.useMemo)(()=>{if(P===`idle`)return[];let e=e=>e?`done`:P===`err`?`err`:`todo`,t=[{label:a(`读录下的网页`),s:P===`read`?`now`:P===`err`&&!H.length&&R===0?`err`:`done`}],n=P===`done`||P===`stopped`||P===`err`,r=n?H.length:Math.max(R,1);for(let i=1;i<=r;i++){let r=H.find(e=>e.n===i),o=!n&&i===R;t.push({label:a(`第 {n} 轮：写工程`,{n:i}),s:r||o&&P===`shot`?`done`:o?P===`write`?`now`:`todo`:e(r),sub:o&&P===`write`?a(`已写 {n} 个字`,{n:B}):void 0}),t.push({label:a(`第 {n} 轮：截图对照`,{n:i}),s:r?`done`:o&&P===`shot`?`now`:e(r),sub:r?a(`和原网页差 {pct}`,{pct:Y(r.diff)}):void 0})}return t},[P,R,H,B]),ke=P===`read`?a(`正在读录下的网页…`):P===`write`?a(`第 {n} 轮：模型在写工程…`,{n:R}):P===`shot`?a(`第 {n} 轮：截图和原网页对照…`,{n:R}):``,Ae=(0,O.useRef)(null),je=(0,O.useRef)(null),Me=(0,O.useRef)(!1),Ne=e=>t=>{if(Me.current)return void(Me.current=!1);let n=t.currentTarget,r=e===`l`?je.current:Ae.current;if(!r)return;let i=n.scrollTop/Math.max(1,n.scrollHeight-n.clientHeight);Me.current=!0,r.scrollTop=i*(r.scrollHeight-r.clientHeight)};if(r)return(0,k.jsx)(`div`,{className:`ai ai-center`,"aria-busy":`true`});if(t)return(0,k.jsx)(`div`,{className:`ai ai-center`,children:(0,k.jsx)(u,{icon:t===`nosites`?x:(0,k.jsx)(_,{size:36}),title:a(t===`magpie`?`没找到 magpie`:t===`app`?`Captae 没有打开`:`素材库里还没有复刻的网站`),text:a(t===`magpie`?`用 AI 复刻要经过这台电脑上 magpie 的模型网关。打开 magpie 后再试。`:t===`app`?`复刻的网站在 Captae 的素材库里，打开 Captae 后再试。`:`先在网页上点右键「复刻整站…」，录好以后再来。`),action:(0,k.jsx)(w,{variant:`secondary`,size:`sm`,icon:(0,k.jsx)(g,{icon:C,size:14}),onClick:be,children:a(`再检查一次`)})})});let Pe=h.find(e=>e.id===y),Fe=!!Pe?.project||H.length>0;return(0,k.jsxs)(`div`,{className:`ai`,children:[(0,k.jsxs)(`header`,{className:`ai-head`,children:[(0,k.jsx)(_,{size:22}),(0,k.jsx)(`h1`,{children:a(`用 AI 复刻成可改的工程`)}),(0,k.jsx)(`span`,{className:`ai-via`,children:a(`经这台电脑上的 magpie`)})]}),(0,k.jsxs)(`section`,{className:`ai-pick`,"aria-label":a(`复刻什么`),children:[(0,k.jsx)(A,{label:a(`复刻过的网站`),disabled:Q,value:y==null?null:String(y),onChange:e=>b(Number(e)),options:h.map(e=>({value:String(e.id),label:e.title,description:`${new URL(e.url).host} · ${e.when}`}))}),(0,k.jsx)(A,{label:a(`哪一页`),disabled:Q||xe.length<2,value:String(re),onChange:e=>ie(Number(e)),options:xe.map((e,t)=>({value:String(t),label:e.title||e.url,description:new URL(e.url).pathname}))}),(0,k.jsx)(A,{label:a(`模型`),disabled:Q,value:p,onChange:Se,options:l.map(e=>({value:e.id,label:e.name,description:e.id}))}),(0,k.jsx)(`div`,{className:`ai-go`,children:Q?(0,k.jsx)(w,{variant:`secondary`,icon:(0,k.jsx)(g,{icon:S,size:15}),onClick:Ee,children:a(`停止`)}):(0,k.jsx)(w,{className:`cp-pill`,disabled:!Z||!M||!p,icon:(0,k.jsx)(g,{icon:ee,size:15}),onClick:we,children:H.length?a(`重新复刻`):a(`开始`)})}),(0,k.jsxs)(`p`,{className:`ai-note`,children:[a(`网页的截图和文字会发给 magpie 里选的模型，用的是 magpie 里的额度。写好以后截图和原网页对照，差得多就再改，最多 {n} 轮。`,{n:de}),Z&&!Z.outline&&(0,k.jsxs)(k.Fragment,{children:[` `,a(`这一页是旧版录的，没有网页大纲，只能照截图写，会差一些。`)]}),Fe&&!Q&&(0,k.jsxs)(k.Fragment,{children:[` `,a(`这个网站已经有 AI 复刻的工程，开始以后旧的会整个移到{trash}。`,{trash:a(ve)})]})]})]}),P!==`idle`&&(0,k.jsxs)(`section`,{className:`ai-run`,"aria-live":`polite`,children:[(0,k.jsxs)(`div`,{className:`ai-status`,children:[Q?(0,k.jsx)(F,{phases:[ke],phase:0,variant:`plain`,size:`sm`}):(0,k.jsx)(`span`,{className:`ai-result`,"data-tone":P===`err`?`err`:P===`stopped`?`warn`:`ok`,children:P===`done`&&$?a(`好了：第 {n} 轮和原网页最接近，差 {pct}。`,{n:$.n,pct:Y($.diff)}):P===`stopped`?$?a(`停下了，留下了第 {n} 轮（差 {pct}）。`,{n:$.n,pct:Y($.diff)}):a(`停下了，还没有写出工程。`):J}),De>0&&(0,k.jsx)(`span`,{className:`ai-tokens`,children:a(`已用 {n} token`,{n:me(De)})}),(0,k.jsx)(`span`,{className:`ai-actions`,children:$&&!Q&&(0,k.jsxs)(k.Fragment,{children:[(0,k.jsx)(w,{variant:`secondary`,size:`sm`,icon:(0,k.jsx)(g,{icon:T,size:14}),onClick:()=>c({t:`open`,target:{asset:y}}).catch(()=>void 0),children:a(`在 Captae 里查看`)}),(0,k.jsx)(w,{size:`sm`,className:`cp-pill`,icon:(0,k.jsx)(g,{icon:E,size:14}),onClick:()=>D&&window.open(ge(D,`/__captae/project/`),`_blank`,`noopener`),children:a(`打开工程`)})]})})]}),(0,k.jsx)(f,{steps:Oe})]}),(0,k.jsxs)(`section`,{className:`ai-compare`,children:[(0,k.jsxs)(`figure`,{children:[(0,k.jsxs)(`figcaption`,{children:[a(`原网页`),Pe&&(0,k.jsx)(`span`,{children:new URL(Z?.url||Pe.url).host})]}),(0,k.jsx)(`div`,{className:`ai-shot`,ref:Ae,onScroll:Ne(`l`),children:M&&(0,k.jsx)(`img`,{src:M,alt:a(`原网页的整页截图`)})})]}),(0,k.jsxs)(`figure`,{children:[(0,k.jsxs)(`figcaption`,{children:[a(`AI 复刻的`),$&&(0,k.jsx)(`span`,{children:a(`第 {n} 轮 · 差 {pct}`,{n:$.n,pct:Y($.diff)})})]}),(0,k.jsx)(`div`,{className:`ai-shot`,ref:je,onScroll:Ne(`r`),children:$?(0,k.jsx)(`img`,{src:$.shot,alt:a(`AI 复刻的工程的整页截图`)}):(0,k.jsx)(`div`,{className:`ai-empty`,children:Q?(0,k.jsx)(F,{phases:[ke],phase:0,size:`sm`}):a(`点「开始」以后，这里显示 AI 写出来的样子。`)})})]})]})]})}n(Object.assign({"../../i18n/locales/de/common.json":()=>l(()=>import(`./i18n/de-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/de/popup.json":()=>l(()=>import(`./i18n/de-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/en/common.json":()=>l(()=>import(`./i18n/en-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/en/popup.json":()=>l(()=>import(`./i18n/en-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/es/common.json":()=>l(()=>import(`./i18n/es-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/es/popup.json":()=>l(()=>import(`./i18n/es-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/fr/common.json":()=>l(()=>import(`./i18n/fr-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/fr/popup.json":()=>l(()=>import(`./i18n/fr-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ja/common.json":()=>l(()=>import(`./i18n/ja-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ja/popup.json":()=>l(()=>import(`./i18n/ja-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ko/common.json":()=>l(()=>import(`./i18n/ko-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/ko/popup.json":()=>l(()=>import(`./i18n/ko-popup.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/zh-TW/common.json":()=>l(()=>import(`./i18n/zh-TW-common.js`).then(e=>e.default),[],import.meta.url),"../../i18n/locales/zh-TW/popup.json":()=>l(()=>import(`./i18n/zh-TW-popup.js`).then(e=>e.default),[],import.meta.url)}));async function be(){let e=d?await c({t:`lang`}).catch(()=>null):new URLSearchParams(location.search).get(`lang`)||`zh-CN`;await s(r(e)??r(navigator.language)??`en`)}b(d?`system`:o()),v().then(be).catch(e=>console.error(e)).finally(()=>(0,D.createRoot)(document.getElementById(`root`)).render((0,k.jsx)(O.StrictMode,{children:(0,k.jsx)(ye,{})})));