import{O as e,k as t,p as n}from"./parts.js";var r=[[`path`,{d:`M9 1.99994C10.6569 1.99994 12 3.34308 12 4.99994V18.9999C12 20.6568 10.6569 21.9999 9 21.9999C7.513 21.9999 6.27868 20.9181 6.04124 19.4985C5.99765 19.2379 5.76422 18.9999 5.5 18.9999C3.567 18.9999 2 17.4329 2 15.4999C2 14.4932 2.42496 13.5853 3.10536 12.9465C3.55702 12.5225 3.69627 11.6846 3.40597 11.1373C3.14681 10.6488 3 10.0915 3 9.49994C3 8.03508 3.89998 6.78115 5.17714 6.25964C5.6621 6.06162 6 5.52377 6 4.99994C6 3.34308 7.34315 1.99994 9 1.99994Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M15 1.99994C13.3431 1.99994 12 3.34308 12 4.99994V18.9999C12 20.6568 13.3431 21.9999 15 21.9999C16.487 21.9999 17.7213 20.9181 17.9588 19.4985C18.0024 19.2379 18.2358 18.9999 18.5 18.9999C20.433 18.9999 22 17.4329 22 15.4999C22 14.4932 21.575 13.5853 20.8946 12.9465C20.443 12.5225 20.3037 11.6846 20.594 11.1373C20.8532 10.6488 21 10.0915 21 9.49994C21 8.03508 20.1 6.78115 18.8229 6.25964C18.3379 6.06162 18 5.52377 18 4.99994C18 3.34308 16.6569 1.99994 15 1.99994Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M12 9.99994C12 11.1045 11.1046 11.9999 10 11.9999C8.89543 11.9999 8 11.1045 8 9.99994`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M16 14.9999C16 13.8954 15.1046 12.9999 14 12.9999C12.8954 12.9999 12 13.8954 12 14.9999`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`3`}]],i=[[`path`,{d:`M9.00005 6C9.00005 6 15 10.4189 15 12C15 13.5812 9 18 9 18`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],a=[[`path`,{d:`M20.0092 2V5.13219C20.0092 5.42605 19.6418 5.55908 19.4537 5.33333C17.6226 3.2875 14.9617 2 12 2C6.47715 2 2 6.47715 2 12C2 17.5228 6.47715 22 12 22C17.5228 22 22 17.5228 22 12`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],o=[[`path`,{d:`M4 12C4 8.72077 4 7.08116 4.81382 5.91891C5.1149 5.48891 5.48891 5.1149 5.91891 4.81382C7.08116 4 8.72077 4 12 4C15.2792 4 16.9188 4 18.0811 4.81382C18.5111 5.1149 18.8851 5.48891 19.1862 5.91891C20 7.08116 20 8.72077 20 12C20 15.2792 20 16.9188 19.1862 18.0811C18.8851 18.5111 18.5111 18.8851 18.0811 19.1862C16.9188 20 15.2792 20 12 20C8.72077 20 7.08116 20 5.91891 19.1862C5.48891 18.8851 5.1149 18.5111 4.81382 18.0811C4 16.9188 4 15.2792 4 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}]],s=t(e(),1),c=n();function l({variant:e=`primary`,size:t=`md`,loading:n=!1,icon:r,iconRight:i,children:a,className:o,disabled:l,onClick:m,onPointerEnter:h,type:v=`button`,ref:y,...b}){let x=typeof a==`string`?a:void 0,S=a!=null&&a!==!1&&a!==``,C=!S&&!!(r||i),w=u.includes(e)?e:`primary`,T=d.includes(t)?t:`md`,E=(0,s.useRef)(null),D=(0,s.useRef)(0),[O,k]=(0,s.useState)(!1);(0,s.useEffect)(()=>k(!0),[]);let A=x??`label`,j=n&&r?`spinner`:g(r),M=g(i),N=`${A}|${j}|${M}`,P=(0,s.useRef)(N);return(0,s.useLayoutEffect)(()=>{let e=E.current;if(!e)return;let t=e.getBoundingClientRect().width,n=D.current,r=P.current!==N;D.current=t,P.current=N,!r||!n||Math.abs(n-t)<.5||window.matchMedia(`(prefers-reduced-motion: reduce)`).matches||e.animate([{width:`${n}px`},{width:`${t}px`}],{duration:480,easing:`cubic-bezier(0.25, 1, 0.5, 1)`})}),(0,c.jsxs)(c.Fragment,{children:[(0,c.jsx)(`style`,{href:`ui-button`,precedence:`default`,children:_}),(0,c.jsxs)(`button`,{type:v,className:[`ui-button`,o].filter(Boolean).join(` `),"data-variant":w,"data-size":T,"data-loading":n||void 0,"data-icon-only":C||void 0,"data-ready":O||void 0,ref:e=>{E.current=e,typeof y==`function`?y(e):y&&(y.current=e)},disabled:l,"aria-busy":n||void 0,"aria-disabled":n||void 0,onClick:e=>{n?e.preventDefault():m?.(e)},onPointerEnter:e=>{let t=e.currentTarget.querySelector(`.ui-button__label`);t&&x&&!b.title&&(t.title=t.scrollWidth>t.clientWidth+1?x:``),h?.(e)},...b,children:[r&&(0,c.jsx)(`span`,{className:`ui-button__icon`,"aria-hidden":`true`,onErrorCapture:f,children:n?(0,c.jsx)(p,{}):r},`icon-${j}`),S&&(0,c.jsx)(`span`,{className:`ui-button__label`,"data-text":x,dir:`auto`,children:a},`label-${A}`),i&&(0,c.jsx)(`span`,{className:`ui-button__icon`,"aria-hidden":`true`,onErrorCapture:f,children:i},`icon-right-${M}`)]})]})}var u=[`primary`,`secondary`,`ghost`,`destructive`],d=[`sm`,`md`,`lg`],f=e=>{e.target instanceof HTMLImageElement&&(e.target.style.visibility=`hidden`)},p=()=>(0,c.jsxs)(`svg`,{className:`ui-button__spinner`,viewBox:`0 0 24 24`,fill:`none`,stroke:`currentColor`,strokeWidth:2,strokeLinecap:`round`,children:[(0,c.jsx)(`circle`,{cx:`12`,cy:`12`,r:`8.5`,opacity:.2}),(0,c.jsx)(`path`,{d:`M12 3.5a8.5 8.5 0 0 1 8.5 8.5`})]}),m=new WeakMap,h=1;function g(e){if(!(0,s.isValidElement)(e)||typeof e.type==`string`)return 0;let t=e.type;return m.has(t)||m.set(t,h++),m.get(t)}var _=`
/* Colors and motion as variables – override them on .ui-button (see Theming in the docs) */
.ui-button {
  --ui-btn-ink: var(--aui-ink, #171717);
  --ui-btn-on-ink: #fafafa;
  --ui-btn-dark-top: #323137;
  --ui-btn-dark-bottom: #201e25;
  --ui-btn-dark-hover-top: #3c3b42;
  --ui-btn-dark-hover-bottom: #29272f;
  --ui-btn-edge-top: #4b4951;
  --ui-btn-edge-mid: #31303a;
  --ui-btn-edge-bottom: #18171b;
  --ui-btn-ring: #0d0d0d;
  --ui-btn-dark-shadow: rgba(0, 0, 0, 0.1);
  --ui-btn-surface: var(--aui-surface, #ffffff);
  --ui-btn-surface-hover: #fafafa;
  --ui-btn-surface-shadow: rgba(0, 0, 0, 0.06);
  --ui-btn-line: var(--aui-border, #e5e5e5);
  --ui-btn-muted: var(--aui-muted, #737373);
  --ui-btn-hover: #404040;
  --ui-btn-fill: #f0f0f0;
  --ui-btn-shine: rgba(255, 255, 255, 0.82);
  --ui-btn-shine-on-ink: rgba(255, 255, 255, 0.95);
  --ui-btn-danger: var(--aui-danger, #c4320a);
  --ui-btn-danger-bg: #ffe9e6;
  --ui-btn-focus: var(--aui-focus, rgba(0, 96, 226, 0.7));
  --ui-btn-ease: cubic-bezier(0.22, 1, 0.36, 1);
  --ui-btn-load: 650ms;

  --h: 40px;
  --px: 16px;
  --gap: 8px;
  --fs: 14px;
  --icon: 18px;
  --radius: var(--aui-radius, 12px);

  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: var(--gap);
  height: var(--h);
  padding: 0 var(--px);
  margin: 0;
  border: 1px solid transparent;
  border-radius: var(--radius);
  font-family: var(--aui-font, "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
  font-size: var(--fs);
  font-weight: 500;
  line-height: 1;
  letter-spacing: -0.01em;
  max-width: 100%;
  min-width: 0;
  white-space: nowrap;
  text-decoration: none;
  cursor: pointer;
  user-select: none;
  -webkit-tap-highlight-color: transparent;
  -webkit-font-smoothing: antialiased;
  transition:
    background-color 160ms ease,
    border-color 160ms ease,
    color 160ms ease,
    box-shadow 160ms ease,
    transform 160ms var(--ui-btn-ease),
    opacity 160ms ease;
}

.ui-button[data-size="sm"] {
  --h: 32px;
  --px: 12px;
  --gap: 6px;
  --fs: 13px;
  --icon: 16px;
  --radius: calc(var(--aui-radius, 12px) - 2px);
}
.ui-button[data-size="lg"] {
  --h: 48px;
  --px: 20px;
  --gap: 10px;
  --fs: 15px;
  --icon: 20px;
  --radius: calc(var(--aui-radius, 12px) + 2px);
}
.ui-button[data-icon-only] {
  width: var(--h);
  padding: 0;
}

/* primary: like the send button */
/* primary: a dark gradient with a light edge running down the border and a 1px ring */
.ui-button[data-variant="primary"] {
  background:
    linear-gradient(var(--ui-btn-dark-top), var(--ui-btn-dark-bottom)) padding-box,
    linear-gradient(var(--ui-btn-edge-top), var(--ui-btn-edge-mid), var(--ui-btn-edge-bottom)) border-box;
  color: var(--ui-btn-on-ink);
  box-shadow:
    0 0 0 1px var(--ui-btn-ring),
    0 2px 4px var(--ui-btn-dark-shadow);
}
.ui-button[data-variant="primary"]:hover:not(:disabled) {
  background:
    linear-gradient(var(--ui-btn-dark-hover-top), var(--ui-btn-dark-hover-bottom)) padding-box,
    linear-gradient(var(--ui-btn-edge-top), var(--ui-btn-edge-mid), var(--ui-btn-edge-bottom)) border-box;
}

/* secondary: white with the card outline */
.ui-button[data-variant="secondary"] {
  background: var(--ui-btn-surface);
  border-color: var(--ui-btn-line);
  color: var(--ui-btn-ink);
  box-shadow: 0 1px 2px var(--ui-btn-surface-shadow);
}
.ui-button[data-variant="secondary"]:hover:not(:disabled) {
  background: var(--ui-btn-surface-hover);
}

/* ghost: a muted label, the gray layer appears on hover */
.ui-button[data-variant="ghost"] {
  background: transparent;
  color: var(--ui-btn-muted);
}
.ui-button[data-variant="ghost"]:hover:not(:disabled) {
  background: var(--ui-btn-fill);
  color: var(--ui-btn-hover);
}

/* destructive: red label on a light red fill */
.ui-button[data-variant="destructive"] {
  background: var(--ui-btn-danger-bg);
  color: var(--ui-btn-danger);
}
.ui-button[data-variant="destructive"]:hover:not(:disabled) {
  background: color-mix(in srgb, var(--ui-btn-danger-bg) 88%, var(--ui-btn-danger));
}
.ui-button[data-variant="destructive"] .ui-button__label::after {
  --ui-btn-shine: rgba(255, 255, 255, 0.82);
}

.ui-button:active:not(:disabled):not([data-loading]) {
  transform: scale(0.97);
}
.ui-button:focus-visible {
  outline: 2px solid var(--ui-btn-focus);
  outline-offset: 2px;
}
.ui-button:disabled {
  opacity: 0.4;
  cursor: default;
}
.ui-button[data-loading] {
  cursor: default;
}

.ui-button__icon {
  display: grid;
  place-items: center;
  flex: none;
  width: var(--icon);
  height: var(--icon);
}
.ui-button__icon {
  overflow: hidden;
}
.ui-button__icon > svg,
.ui-button__icon > img {
  display: block;
  width: 100%;
  height: 100%;
}
.ui-button__icon > img {
  object-fit: contain;
}

/* Morph: the button clips while its width glides; changed parts blur in */
.ui-button {
  overflow: clip;
}
.ui-button[data-ready] .ui-button__label {
  animation: ui-button-label-in 480ms cubic-bezier(0.25, 1, 0.5, 1) both;
}
.ui-button[data-ready] .ui-button__icon {
  animation: ui-button-icon-in 520ms cubic-bezier(0.25, 1, 0.5, 1) both;
}

/* Loading: a band sweeps across a copy of the label, like "Request approval" in the Chat Composer */
/* A label too long for its parent ends in "…" – the full text shows on hover */
.ui-button__label {
  position: relative;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  /* Room for descenders now that the label clips */
  line-height: normal;
}
.ui-button__label::after {
  content: attr(data-text);
  content: attr(data-text) / "";
  position: absolute;
  inset: 0;
  white-space: nowrap;
  color: transparent;
  background: linear-gradient(90deg, transparent 38%, var(--ui-btn-shine) 50%, transparent 62%) 100% 0 / 300% 100%
    no-repeat;
  -webkit-background-clip: text;
  background-clip: text;
  opacity: 0;
  pointer-events: none;
}
.ui-button[data-variant="primary"] .ui-button__label::after {
  --ui-btn-shine: var(--ui-btn-shine-on-ink);
}
.ui-button[data-loading] .ui-button__label {
  color: color-mix(in srgb, currentColor 55%, transparent);
}
.ui-button[data-loading] .ui-button__label::after {
  opacity: 1;
  animation: ui-button-sweep calc(var(--ui-btn-load) * 1.6) linear infinite;
}
.ui-button__spinner {
  animation: ui-button-spin 900ms linear infinite;
}

@keyframes ui-button-label-in {
  from {
    opacity: 0;
    filter: blur(3px);
    transform: translateY(25%);
  }
}
@keyframes ui-button-icon-in {
  from {
    opacity: 0;
    filter: blur(2px);
    transform: scale(0.7);
  }
}

@keyframes ui-button-spin {
  to {
    transform: rotate(1turn);
  }
}

@keyframes ui-button-sweep {
  from {
    background-position: 100% 0;
  }
  to {
    background-position: 0% 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .ui-button[data-ready] .ui-button__label,
  .ui-button[data-ready] .ui-button__icon {
    animation: none;
  }
  .ui-button {
    transition-duration: 1ms;
  }
  .ui-button[data-loading] .ui-button__label::after {
    animation: none;
    opacity: 0;
  }
}

/* Dark mode: follows a .dark class or data-theme="dark" on any ancestor, e.g. <html> */
:where(.dark, [data-theme="dark"]) .ui-button {
  /* primary inverts: a light gradient with dark text */
  --ui-btn-on-ink: #121213;
  --ui-btn-dark-top: #f4f4f5;
  --ui-btn-dark-bottom: #e4e4e7;
  --ui-btn-dark-hover-top: #ffffff;
  --ui-btn-dark-hover-bottom: #ececef;
  --ui-btn-edge-top: #ffffff;
  --ui-btn-edge-mid: #ececef;
  --ui-btn-edge-bottom: #d4d4d8;
  --ui-btn-ring: rgba(0, 0, 0, 0.6);
  --ui-btn-dark-shadow: rgba(0, 0, 0, 0.4);
  --ui-btn-shine-on-ink: rgba(255, 255, 255, 0.9);

  --ui-btn-ink: var(--aui-ink, #ededed);
  --ui-btn-surface: var(--aui-surface, #232326);
  --ui-btn-surface-hover: #2a2a2d;
  --ui-btn-surface-shadow: rgba(0, 0, 0, 0.4);
  --ui-btn-line: var(--aui-border, rgba(255, 255, 255, 0.1));
  --ui-btn-muted: var(--aui-muted, #8f8f8f);
  --ui-btn-hover: #ededed;
  --ui-btn-fill: rgba(255, 255, 255, 0.06);
  --ui-btn-shine: rgba(237, 237, 237, 0.95);
  --ui-btn-danger: var(--aui-danger, #ff8a7a);
  --ui-btn-danger-bg: color-mix(in srgb, var(--aui-red, #ff6b5f) 16%, transparent);
  --ui-btn-focus: var(--aui-focus, rgba(77, 141, 255, 0.8));
}
`;export{r as a,i,o as n,a as r,l as t};