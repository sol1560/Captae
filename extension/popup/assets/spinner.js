import{p as e}from"./parts.js";var t=e();function n({size:e=14,label:n,className:i,...a}){return(0,t.jsxs)(t.Fragment,{children:[(0,t.jsx)(`style`,{href:`ui-spinner`,precedence:`default`,children:r}),(0,t.jsxs)(`svg`,{...a,className:[`ui-spn`,i].filter(Boolean).join(` `),viewBox:`0 0 16 16`,width:e,height:e,...n?{role:`status`,"aria-label":n}:{"aria-hidden":!0},children:[(0,t.jsx)(`circle`,{cx:`8`,cy:`8`,r:`6`,fill:`none`,stroke:`currentColor`,strokeOpacity:`0.2`,strokeWidth:`2`}),(0,t.jsx)(`path`,{d:`M8 2a6 6 0 0 1 6 6`,fill:`none`,stroke:`currentColor`,strokeWidth:`2`,strokeLinecap:`round`})]})]})}var r=`
/* One turn every --ui-spn-speed – override it on .ui-spn (see Theming in the docs) */
.ui-spn {
  --ui-spn-speed: 750ms;
  display: inline-block;
  flex: none;
  vertical-align: middle;
  animation: ui-spn-turn var(--ui-spn-speed) linear infinite;
}
@keyframes ui-spn-turn { to { rotate: 360deg; } }

/* Reduced motion: it still turns – it is the only sign that work goes on – but slowly */
@media (prefers-reduced-motion: reduce) {
  .ui-spn { --ui-spn-speed: 2400ms; }
}
`;export{n as t};