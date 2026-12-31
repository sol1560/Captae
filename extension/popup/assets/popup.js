import{A as e,C as t,D as n,E as r,M as i,O as a,S as o,T as s,_ as c,a as l,b as u,c as d,d as f,f as p,g as m,h,j as g,k as _,l as v,m as y,n as b,o as x,p as S,r as C,s as w,t as T,u as E,v as D,x as O,y as k}from"./parts.js";import{a as A,i as j,n as M,r as N,t as P}from"./button.js";import{t as ee}from"./spinner.js";var F=[[`circle`,{cx:`12`,cy:`12`,r:`10`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M12 8V12`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M12.125 15.75H12M12.25 15.75C12.25 15.8881 12.1381 16 12 16C11.8619 16 11.75 15.8881 11.75 15.75C11.75 15.6119 11.8619 15.5 12 15.5C12.1381 15.5 12.25 15.6119 12.25 15.75Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}]],I=[[`path`,{d:`M18 9.00005C18 9.00005 13.5811 15 12 15C10.4188 15 6 9 6 9`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],L=[[`path`,{d:`M15 6C15 6 9.00001 10.4189 9 12C8.99999 13.5812 15 18 15 18`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],te=[[`path`,{d:`M22 12C22 6.47715 17.5228 2 12 2C6.47715 2 2 6.47715 2 12C2 17.5228 6.47715 22 12 22C17.5228 22 22 17.5228 22 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M8 12.5L10.5 15L16 9`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],ne=[[`path`,{d:`M16.9504 12.1817C17.1981 12.814 16.5076 13.5726 15.1267 15.0899C13.6702 16.6902 12.9201 17.4904 12 17.5C11.0799 17.4904 10.3298 16.6902 8.87331 15.0899C7.49239 13.5726 6.80193 12.814 7.04964 12.1817C7.05868 12.1586 7.06851 12.1359 7.0791 12.1135C7.34928 11.542 8.24477 11.5029 10 11.5002V4.99998C10 4.53501 10 4.30253 10.0511 4.11179C10.1898 3.59414 10.5941 3.1898 11.1118 3.05111C11.3025 3 11.535 3 12 3C12.4649 3 12.6974 3 12.8882 3.05111C13.4058 3.1898 13.8102 3.59414 13.9489 4.11179C14 4.30253 14 4.53501 14 4.99998V11.5002C15.7552 11.5029 16.6507 11.542 16.9209 12.1135C16.9315 12.1359 16.9413 12.1586 16.9504 12.1817Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M5.00006 21H19.0001`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],R=[[`path`,{d:`M4 7C4.58984 7.60684 6.15973 10 7 10C7.84027 10 9.41016 7.60684 10 7M7 9L7 2`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M4 13L4 14.5442C4 17.7892 4 19.4117 4.88607 20.5107C5.06508 20.7327 5.26731 20.9349 5.48933 21.1139C6.58831 22 8.21082 22 11.4558 22C12.1614 22 12.5141 22 12.8372 21.886C12.9044 21.8623 12.9702 21.835 13.0345 21.8043C13.3436 21.6564 13.593 21.407 14.0919 20.9081L18.8284 16.1716C19.4065 15.5935 19.6955 15.3045 19.8478 14.9369C20 14.5694 20 14.1606 20 13.3431V10C20 6.22876 20 4.34315 18.8284 3.17157C17.6569 2 15.7712 2 12 2M13 21.5V21C13 18.1716 13 16.7574 13.8787 15.8787C14.7574 15 16.1716 15 19 15H19.5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],re=[[`circle`,{cx:`12`,cy:`12`,r:`10`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M8 12C8 18 12 22 12 22C12 22 16 18 16 12C16 6 12 2 12 2C12 2 8 6 8 12Z`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M21 15H3`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M21 9H3`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`3`}]],z=[[`path`,{d:`M16.7685 3H8.23147C6.06757 3 4.98562 3 4.39152 3.70888C3.79742 4.41777 3.9697 5.50319 4.31426 7.67402L5.68897 16.3351C5.98587 18.2056 6.416 18.7661 8.18181 19.4563L11.0756 20.5873C11.7796 20.8624 12.1316 21 12.5 21C12.8684 21 13.2204 20.8624 13.9244 20.5873L16.8182 19.4563C18.584 18.7661 19.0141 18.2056 19.311 16.3351L20.6857 7.67402C21.0303 5.50319 21.2026 4.41777 20.6085 3.70888C20.0144 3 18.9324 3 16.7685 3Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M15.5 8H10.5269C9.61889 8 9.43592 8.18899 9.51742 9.09276L9.69841 11.0998C9.76714 11.862 9.94159 12.0141 10.7079 12.0141H13.8631C14.788 12.0141 14.9719 12.2076 14.8706 13.1264L14.7013 14.6624C14.6333 15.2803 14.6139 15.3041 14.0195 15.5038L12.7852 15.9187C12.4624 16.0271 12.4565 16.0271 12.1337 15.9187L10.7602 15.4571C10.3907 15.3329 10.2668 15.1818 10.2007 14.8117`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],B=[[`circle`,{cx:`7.5`,cy:`7.5`,r:`1.5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M2.5 12C2.5 7.52166 2.5 5.28249 3.89124 3.89124C5.28249 2.5 7.52166 2.5 12 2.5C16.4783 2.5 18.7175 2.5 20.1088 3.89124C21.5 5.28249 21.5 7.52166 21.5 12C21.5 16.4783 21.5 18.7175 20.1088 20.1088C18.7175 21.5 16.4783 21.5 12 21.5C7.52166 21.5 5.28249 21.5 3.89124 20.1088C2.5 18.7175 2.5 16.4783 2.5 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M5 21C9.37246 15.775 14.2741 8.88406 21.4975 13.5424`,stroke:`currentColor`,strokeWidth:`1.5`,key:`2`}]],ie=[[`path`,{d:`M9.14339 10.691L9.35031 10.4841C11.329 8.50532 14.5372 8.50532 16.5159 10.4841C18.4947 12.4628 18.4947 15.671 16.5159 17.6497L13.6497 20.5159C11.671 22.4947 8.46279 22.4947 6.48405 20.5159C4.50532 18.5372 4.50532 15.329 6.48405 13.3503L6.9484 12.886`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M17.0516 11.114L17.5159 10.6497C19.4947 8.67095 19.4947 5.46279 17.5159 3.48405C15.5372 1.50532 12.329 1.50532 10.3503 3.48405L7.48405 6.35031C5.50532 8.32904 5.50532 11.5372 7.48405 13.5159C9.46279 15.4947 12.671 15.4947 14.6497 13.5159L14.8566 13.309`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}]],ae=[[`path`,{d:`M6.00449 12.5V12M18.0045 12.5V12M12.0045 12.5V12M7.00449 12.5C7.00449 11.9477 6.55677 11.5 6.00449 11.5C5.4522 11.5 5.00449 11.9477 5.00449 12.5C5.00449 13.0523 5.4522 13.5 6.00449 13.5C6.55677 13.5 7.00449 13.0523 7.00449 12.5ZM19.0045 12.5C19.0045 11.9477 18.5568 11.5 18.0045 11.5C17.4522 11.5 17.0045 11.9477 17.0045 12.5C17.0045 13.0523 17.4522 13.5 18.0045 13.5C18.5568 13.5 19.0045 13.0523 19.0045 12.5ZM13.0045 12.5C13.0045 11.9477 12.5568 11.5 12.0045 11.5C11.4522 11.5 11.0045 11.9477 11.0045 12.5C11.0045 13.0523 11.4522 13.5 12.0045 13.5C12.5568 13.5 13.0045 13.0523 13.0045 12.5Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],V=[[`path`,{d:`M7 9.5C7 10.8807 5.88071 12 4.5 12C3.11929 12 2 10.8807 2 9.5C2 8.11929 3.11929 7 4.5 7C5.88071 7 7 8.11929 7 9.5ZM7 9.5V2C7.33333 2.5 7.6 4.6 10 5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`circle`,{cx:`10.5`,cy:`19.5`,r:`2.5`,stroke:`currentColor`,strokeWidth:`1.5`,key:`1`}],[`circle`,{cx:`20`,cy:`18`,r:`2`,stroke:`currentColor`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M13 19.5L13 11C13 10.09 13 9.63502 13.2466 9.35248C13.4932 9.06993 13.9938 9.00163 14.9949 8.86504C18.0085 8.45385 20.2013 7.19797 21.3696 6.42937C21.6498 6.24509 21.7898 6.15295 21.8949 6.20961C22 6.26627 22 6.43179 22 6.76283V17.9259`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`3`}],[`path`,{d:`M13 13C17.8 13 21 10.6667 22 10`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`4`}]],oe=[[`path`,{d:`M16.5 2V5M7.5 2V5M12 2V5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M13 3.5H11C7.70017 3.5 6.05025 3.5 5.02513 4.52513C4 5.55025 4 7.20017 4 10.5V15C4 18.2998 4 19.9497 5.02513 20.9749C6.05025 22 7.70017 22 11 22H13C16.2998 22 17.9497 22 18.9749 20.9749C20 19.9497 20 18.2998 20 15V10.5C20 7.20017 20 5.55025 18.9749 4.52512C17.9497 3.5 16.2998 3.5 13 3.5Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M8 15H12M8 11H16`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}]],se=[[`path`,{d:`M2.50012 7.5H21.5001`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M17.0001 2.5L14.0001 7.5`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M10.0001 2.5L7.00012 7.5`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M2.5 12C2.5 7.52166 2.5 5.28249 3.89124 3.89124C5.28249 2.5 7.52166 2.5 12 2.5C16.4783 2.5 18.7175 2.5 20.1088 3.89124C21.5 5.28249 21.5 7.52166 21.5 12C21.5 16.4783 21.5 18.7175 20.1088 20.1088C18.7175 21.5 16.4783 21.5 12 21.5C7.52166 21.5 5.28249 21.5 3.89124 20.1088C2.5 18.7175 2.5 16.4783 2.5 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`3`}],[`path`,{d:`M14.9531 14.8948C14.8016 15.5215 14.0857 15.9644 12.6539 16.8502C11.2697 17.7064 10.5777 18.1346 10.0199 17.9625C9.78934 17.8913 9.57925 17.7562 9.40982 17.57C9 17.1198 9 16.2465 9 14.5C9 12.7535 9 11.8802 9.40982 11.4299C9.57925 11.2438 9.78934 11.1087 10.0199 11.0375C10.5777 10.8654 11.2697 11.2936 12.6539 12.1498C14.0857 13.0356 14.8016 13.4785 14.9531 14.1052C15.0156 14.3639 15.0156 14.6361 14.9531 14.8948Z`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`4`}]],H=[[`path`,{d:`M15.5 12C15.5 13.933 13.933 15.5 12 15.5C10.067 15.5 8.5 13.933 8.5 12C8.5 10.067 10.067 8.5 12 8.5C13.933 8.5 15.5 10.067 15.5 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M21.011 14.0965C21.5329 13.9558 21.7939 13.8854 21.8969 13.7508C22 13.6163 22 13.3998 22 12.9669V11.0332C22 10.6003 22 10.3838 21.8969 10.2493C21.7938 10.1147 21.5329 10.0443 21.011 9.90358C19.0606 9.37759 17.8399 7.33851 18.3433 5.40087C18.4817 4.86799 18.5509 4.60156 18.4848 4.44529C18.4187 4.28902 18.2291 4.18134 17.8497 3.96596L16.125 2.98673C15.7528 2.77539 15.5667 2.66972 15.3997 2.69222C15.2326 2.71472 15.0442 2.90273 14.6672 3.27873C13.208 4.73448 10.7936 4.73442 9.33434 3.27864C8.95743 2.90263 8.76898 2.71463 8.60193 2.69212C8.43489 2.66962 8.24877 2.77529 7.87653 2.98663L6.15184 3.96587C5.77253 4.18123 5.58287 4.28891 5.51678 4.44515C5.45068 4.6014 5.51987 4.86787 5.65825 5.4008C6.16137 7.3385 4.93972 9.37763 2.98902 9.9036C2.46712 10.0443 2.20617 10.1147 2.10308 10.2492C2 10.3838 2 10.6003 2 11.0332V12.9669C2 13.3998 2 13.6163 2.10308 13.7508C2.20615 13.8854 2.46711 13.9558 2.98902 14.0965C4.9394 14.6225 6.16008 16.6616 5.65672 18.5992C5.51829 19.1321 5.44907 19.3985 5.51516 19.5548C5.58126 19.7111 5.77092 19.8188 6.15025 20.0341L7.87495 21.0134C8.24721 21.2247 8.43334 21.3304 8.6004 21.3079C8.76746 21.2854 8.95588 21.0973 9.33271 20.7213C10.7927 19.2644 13.2088 19.2643 14.6689 20.7212C15.0457 21.0973 15.2341 21.2853 15.4012 21.3078C15.5682 21.3303 15.7544 21.2246 16.1266 21.0133L17.8513 20.034C18.2307 19.8187 18.4204 19.711 18.4864 19.5547C18.5525 19.3984 18.4833 19.132 18.3448 18.5991C17.8412 16.6616 19.0609 14.6226 21.011 14.0965Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}]],ce=[[`path`,{d:`M9.52393 14.4365L14.437 9.52348`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M21.0162 16.0088H19.0124M16.0068 21.0192V19.0151`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M2.98291 7.99188H4.98664M7.99224 2.98149V4.98565`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M15.1076 12.5688C16.2476 13.3084 17.4163 13.1111 18.2706 12.2566L21.2649 9.26163C22.2431 8.28329 22.2431 6.69709 21.2649 5.71875L18.2796 2.73282C17.3015 1.75448 15.7156 1.75448 14.7375 2.73282L11.7431 5.72784C11.0414 6.42973 10.6362 7.76376 11.4661 8.91014`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`3`}],[`path`,{d:`M12.569 15.1086C13.3084 16.2489 13.1111 17.4178 12.2569 18.2723L9.26249 21.2673C8.28436 22.2456 6.69849 22.2456 5.72036 21.2673L2.73506 18.2813C1.75693 17.303 1.75693 15.7168 2.73506 14.7385L5.72944 11.7435C6.43119 11.0416 7.76493 10.6363 8.91107 11.4664`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`4`}]],le=[[`path`,{d:`M2 11C2 7.70017 2 6.05025 3.02513 5.02513C4.05025 4 5.70017 4 9 4H10C13.2998 4 14.9497 4 15.9749 5.02513C17 6.05025 17 7.70017 17 11V13C17 16.2998 17 17.9497 15.9749 18.9749C14.9497 20 13.2998 20 10 20H9C5.70017 20 4.05025 20 3.02513 18.9749C2 17.9497 2 16.2998 2 13V11Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M17 8.90585L17.1259 8.80196C19.2417 7.05623 20.2996 6.18336 21.1498 6.60482C22 7.02628 22 8.42355 22 11.2181V12.7819C22 15.5765 22 16.9737 21.1498 17.3952C20.2996 17.8166 19.2417 16.9438 17.1259 15.198L17 15.0941`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}],[`circle`,{cx:`11.5`,cy:`9.5`,r:`1.5`,stroke:`currentColor`,strokeWidth:`1.5`,key:`2`}]],U=e(),W=i(g(),1),G=y();function ue({trigger:e,items:t,align:n=`start`,side:r=`bottom`,title:i,header:a,open:o,defaultOpen:s=!1,onOpenChange:c,menuClassName:l,width:u,empty:d=`Nothing here yet`,className:f,"aria-label":p}){let m=(0,W.useId)(),h=`${m}-trigger`,g=`${m}-menu`,_=`${m}-title`,[v,y]=(0,W.useState)(s),b=o??v,x=(0,W.useRef)(null),S=(0,W.useRef)(null),C=(0,W.useRef)(`first`),w=(0,W.useRef)(!b);b||(w.current=!0);let T=(0,W.useRef)(h),E=Array.isArray(t)?t.filter(Boolean):[],D=e=>{e!==b&&(o===void 0&&y(e),c?.(e))},O=()=>pe(x.current,S.current),k=e=>{e===`now`&&O()?.focus({preventScroll:!0}),D(!1),e===!0&&J(O())},A=e=>{C.current=e?.detail?`menu`:`first`,D(!b)};(0,W.useEffect)(()=>{let e=O();e&&(e.id||=h,e.hasAttribute(`aria-haspopup`)||e.setAttribute(`aria-haspopup`,`menu`),T.current=e.id)},[]),(0,W.useLayoutEffect)(()=>{let e=S.current;if(!b||!e)return;me(e);let t=()=>x.current&&ge(e,x.current.getBoundingClientRect(),r,n,6);t(),window.addEventListener(`resize`,t),window.addEventListener(`scroll`,t,!0);let i=typeof ResizeObserver>`u`?null:new ResizeObserver(t);return i?.observe(e),()=>{window.removeEventListener(`resize`,t),window.removeEventListener(`scroll`,t,!0),i?.disconnect(),he(e)}},[b,r,n]),(0,W.useEffect)(()=>{if(!b)return;let e=S.current?.querySelector(`:scope > .ui-dm__list`),t=C.current;if(!e||!w.current)return;if(t===`menu`)return e.focus({preventScroll:!0});let n=K(e),r=n.find(e=>e.getAttribute(`aria-checked`)===`true`);q((t===`last`?n[n.length-1]:r??n[0])??e)},[b]),(0,W.useEffect)(()=>{if(!b)return;let e=e=>{x.current?.contains(e.target)||k(!1)};return document.addEventListener(`pointerdown`,e,!0),()=>document.removeEventListener(`pointerdown`,e,!0)});let j=e=>{b||e.key!==`ArrowDown`&&e.key!==`ArrowUp`||S.current?.contains(e.target)||(e.preventDefault(),C.current=e.key===`ArrowUp`?`last`:`first`,D(!0))},M=e=>{let t=e.relatedTarget;b&&t&&!x.current?.contains(t)&&k(!1)},N={id:h,"aria-haspopup":`menu`,"aria-expanded":b,"aria-controls":b?g:void 0,onClick:A};return(0,G.jsxs)(`span`,{ref:x,className:[`ui-dm`,f].filter(Boolean).join(` `),onKeyDown:j,onBlur:M,children:[(0,G.jsx)(`style`,{href:`ui-dropdown-menu`,precedence:`default`,children:be}),e({open:b,toggle:A,triggerProps:N}),b&&(0,G.jsxs)(`div`,{ref:S,className:[`ui-dm__panel`,l].filter(Boolean).join(` `),popover:`manual`,"data-side":r,"data-align":n,style:u==null?void 0:{width:u,maxWidth:`calc(100vw - 16px)`},children:[a,i&&(0,G.jsx)(`span`,{className:`ui-dm__title`,id:_,children:i}),(0,G.jsx)(de,{id:g,items:E,empty:d,labelledBy:i?_:p?void 0:T.current,label:i?void 0:p,onPick:()=>k(!0),onClose:k})]})]})}function de({id:e,items:t,empty:n,labelledBy:r,label:i,onPick:a,onClose:o,onBack:s}){let c=(0,W.useId)(),l=(0,W.useRef)(null),[u,d]=(0,W.useState)(null),[f,p]=(0,W.useState)(null),m=(0,W.useRef)(0),h=(0,W.useRef)(null),g=(0,W.useRef)({text:``,at:0});(0,W.useEffect)(()=>()=>window.clearTimeout(m.current),[]);let _=()=>{window.clearTimeout(m.current),h.current=null},v=(e,t,n)=>{window.clearTimeout(m.current),h.current=n,m.current=window.setTimeout(()=>{h.current=null,e()},t)},y=e=>l.current?.querySelector(`:scope > [data-index="${e}"]`)??null,b=(e,t)=>{_(),p(n=>n?.index===e?t?{index:e,focus:t}:n:{index:e,focus:t}),t&&f?.index===e&&q(K(document.getElementById(`${c}-sub`)?.querySelector(`.ui-dm__list`)??null)[0])},x=()=>{let e=f?.index;p(null),e!=null&&q(y(e))},S=(e,n)=>{let r=t[e];r&&!r.disabled&&(r.submenu?!n&&f?.index===e&&!f.focus?p(null):b(e,n):(r.onSelect?.(),r.keepOpen||a()))},C=e=>{let n=Date.now();g.current.text=n-g.current.at>700?e:g.current.text+e,g.current.at=n;let r=g.current.text.toLowerCase(),i=K(l.current),a=i.indexOf(document.activeElement),o=r.length===1?a+1:Math.max(a,0);for(let e=0;e<i.length;e++){let n=i[(o+e)%i.length];if((t[Number(n.dataset.index)]?.label??``).toLowerCase().startsWith(r))return q(n)}},w=e=>{let n=K(l.current),r=n.indexOf(document.activeElement),i=r>=0?Number(n[r].dataset.index):-1,a=i>=0?t[i]:void 0,c=()=>{e.preventDefault(),e.stopPropagation()},u=e=>{c(),f&&p(null),n.length&&q(n[(e+n.length)%n.length])};switch(e.key){case`ArrowDown`:return u(r+1);case`ArrowUp`:return u(r<0?-1:r-1);case`Home`:case`PageUp`:return u(0);case`End`:case`PageDown`:return u(-1);case`ArrowRight`:a?.submenu&&(c(),b(i,!0));return;case`ArrowLeft`:s&&(c(),s());return;case`Escape`:return c(),s?s():o(`now`);case`Enter`:case` `:return c(),e.key===` `&&Date.now()-g.current.at<700?C(` `):S(i,!0);case`Tab`:return o(`now`);default:e.key.length!==1||e.metaKey||e.ctrlKey||e.altKey||(c(),C(e.key))}},T=e=>{let t=e.target;if(t===l.current||t.parentElement!==l.current)return d(null);d({top:t.offsetTop,height:t.offsetHeight,danger:t.hasAttribute(`data-danger`)})},E=e=>{let t=e.relatedTarget;t&&t.parentElement===l.current||d(null)},D=f?t[f.index]?.submenu:void 0;return(0,G.jsxs)(G.Fragment,{children:[(0,G.jsxs)(`div`,{ref:l,id:e,className:`ui-dm__list`,role:`menu`,"aria-orientation":`vertical`,"aria-labelledby":r,"aria-label":i,tabIndex:-1,onKeyDown:w,onFocus:T,onBlur:E,onPointerLeave:()=>{_(),l.current?.contains(document.activeElement)&&document.activeElement!==l.current&&l.current?.focus({preventScroll:!0})},children:[u&&(0,G.jsx)(`span`,{className:`ui-dm__glow`,"aria-hidden":`true`,"data-danger":u.danger||void 0,style:{transform:`translateY(${u.top}px)`,height:u.height}}),t.length===0&&(0,G.jsx)(`span`,{className:`ui-dm__empty`,children:n}),t.map((e,t)=>{let n=e.checked!==void 0&&!e.submenu,r=n?e.type===`checkbox`?`menuitemcheckbox`:`menuitemradio`:`menuitem`,i=f?.index===t;return(0,G.jsxs)(W.Fragment,{children:[e.divider&&t>0&&(0,G.jsx)(`span`,{className:`ui-dm__sep`,role:`separator`}),(0,G.jsxs)(`div`,{className:`ui-dm__item`,role:r,tabIndex:-1,"data-index":t,"aria-checked":n?!!e.checked:void 0,"aria-disabled":e.disabled||void 0,"aria-haspopup":e.submenu?`menu`:void 0,"aria-expanded":e.submenu?i:void 0,"aria-controls":e.submenu&&i?`${c}-sub-list`:void 0,"data-danger":e.danger||void 0,"data-rich":e.description?``:void 0,"data-open":i||void 0,onPointerDown:e=>e.preventDefault(),onPointerMove:n=>{let r=n.currentTarget;e.disabled?document.activeElement!==l.current&&l.current?.focus({preventScroll:!0}):(document.activeElement!==r&&r.focus({preventScroll:!0}),e.submenu?i?_():h.current!==t&&v(()=>b(t,!1),90,t):f?h.current!==-1&&v(()=>p(null),220,-1):_())},onClick:e=>S(t,e.detail===0),children:[(e.logo||e.icon)&&(0,G.jsx)(`span`,{className:`ui-dm__icon`,"data-logo":e.logo?``:void 0,"aria-hidden":`true`,children:e.logo??(0,G.jsx)(Y,{icon:e.icon})}),(0,G.jsxs)(`span`,{className:`ui-dm__label`,children:[(0,G.jsx)(`span`,{className:`ui-dm__text`,title:e.label,children:e.label}),e.description&&(0,G.jsx)(`span`,{className:`ui-dm__desc`,title:e.description,children:e.description})]}),e.shortcut&&(0,G.jsx)(`kbd`,{className:`ui-dm__kbd`,children:e.shortcut}),e.submenu&&(0,G.jsx)(`span`,{className:`ui-dm__more`,"aria-hidden":`true`,children:(0,G.jsx)(ve,{})}),n&&(0,G.jsx)(`span`,{className:`ui-dm__check`,"aria-hidden":`true`,children:e.checked&&(0,G.jsx)(ye,{})})]})]},`${t}-${e.label}`)})]}),f&&D&&(0,G.jsx)(fe,{id:`${c}-sub`,listId:`${c}-sub-list`,row:()=>y(f.index),items:D,focus:f.focus,label:t[f.index]?.label,onEnter:()=>_(),onBack:x,onPick:a,onClose:o})]})}function fe({id:e,listId:t,row:n,items:r,focus:i,label:a,onEnter:o,onBack:s,onPick:c,onClose:l}){let u=(0,W.useRef)(null);return(0,W.useLayoutEffect)(()=>{let e=u.current;if(!e)return;me(e);let t=()=>{let t=n()?.getBoundingClientRect();t&&ge(e,new DOMRect(t.left-4,t.top-4,t.width+8,t.height+8),`right`,`start`,4)};return t(),window.addEventListener(`resize`,t),window.addEventListener(`scroll`,t,!0),()=>{window.removeEventListener(`resize`,t),window.removeEventListener(`scroll`,t,!0),he(e)}},[]),(0,W.useEffect)(()=>{i&&q(K(u.current?.querySelector(`.ui-dm__list`)??null)[0])},[i]),(0,G.jsx)(`div`,{ref:u,id:e,className:`ui-dm__panel`,"data-sub":``,popover:`manual`,onPointerEnter:o,children:(0,G.jsx)(de,{id:t,items:r,label:a,onPick:c,onClose:l,onBack:s})})}var K=e=>e?[...e.querySelectorAll(`:scope > [role^="menuitem"]:not([aria-disabled="true"])`)]:[];function q(e){e&&(e.focus({preventScroll:!0}),e.scrollIntoView?.({block:`nearest`}))}function pe(e,t){if(!e)return null;let n=e.querySelectorAll(`button, [href], input, [tabindex]`);for(let e of n)if(!t?.contains(e))return e;return null}var J=e=>window.setTimeout(()=>{let t=document.activeElement;e?.isConnected&&(!t||t===document.body)&&e.focus({preventScroll:!0})});function me(e){S(e)}function he(e){`hidePopover`in e&&e.isConnected&&e.matches(`:popover-open`)&&e.hidePopover()}function ge(e,t,n,r,i){e.style.setProperty(`--ui-dm-trigger-w`,`${Math.round(t.width)}px`);let a=document.documentElement.clientWidth||window.innerWidth,o=window.innerHeight;e.style.maxHeight=``;let s=e.offsetWidth,c=e.offsetHeight,l={bottom:o-t.bottom-i-8,top:t.top-i-8,right:a-t.right-i-8,left:t.left-i-8},u={top:`bottom`,bottom:`top`,left:`right`,right:`left`},d=n,f=r,p,m,h=d===`top`||d===`bottom`;if(l[d]<(h?c:s)&&l[u[d]]>l[d]&&(d=u[d]),!h&&l[d]<s)d=`bottom`,p=t.bottom-2,m=Math.min(Math.max(8,t.left+16),a-8-s),e.style.maxHeight=`${Math.max(120,o-p-8)}px`;else if(d===`top`||d===`bottom`){let n=Math.min(c,Math.max(120,l[d]));p=d===`bottom`?t.bottom+i:t.top-i-n,m=f===`start`?t.left:t.right-s,f===`start`&&m+s>a-8&&t.right-s>=8?(f=`end`,m=t.right-s):f===`end`&&m<8&&t.left+s<=a-8&&(f=`start`,m=t.left),m=Math.min(Math.max(8,m),a-8-s),c>n&&(e.style.maxHeight=`${n}px`)}else m=d===`right`?t.right+i:t.left-i-s,p=f===`start`?t.top:t.bottom-c,p+c>o-8&&(p=Math.max(8,o-8-c)),p<8&&(p=8),c>o-16&&(e.style.maxHeight=`${o-16}px`);e.style.top=`${Math.round(p)}px`,e.style.left=`${Math.round(m)}px`,e.dataset.side=d,e.dataset.align=f}var _e=e=>Array.isArray(e)&&e.length>0&&e.every(e=>Array.isArray(e)&&typeof e[0]==`string`);function Y({icon:e}){return _e(e)?(0,G.jsx)(`svg`,{viewBox:`0 0 24 24`,fill:`none`,focusable:`false`,children:e.map(([e,{key:t,...n}],r)=>(0,W.createElement)(e,{...n,key:String(t??r)}))}):(0,G.jsx)(G.Fragment,{children:e})}function ve(){return(0,G.jsx)(`svg`,{viewBox:`0 0 24 24`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.5`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,G.jsx)(`path`,{d:`M9 6s6 4.42 6 6-6 6-6 6`})})}function ye(){return(0,G.jsx)(`svg`,{viewBox:`0 0 24 24`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.8`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,G.jsx)(`path`,{className:`ui-dm__tick`,d:`M5 14 8.5 17.5 19 6.5`,pathLength:1})})}var be=`
/* Colors and motion as variables – override them on .ui-dm (see Theming in the docs) */
.ui-dm {
  --ui-dm-surface: var(--aui-overlay, var(--aui-surface, #ffffff));
  --ui-dm-ink: var(--aui-ink, #171717);
  --ui-dm-text: var(--aui-ink, #262626);
  --ui-dm-icon: var(--aui-muted, #8f8f8f);
  --ui-dm-faint: var(--aui-placeholder, #a3a3a3);
  --ui-dm-line: var(--aui-border, #ececec);
  --ui-dm-glow: #f4f4f5;
  --ui-dm-danger: var(--aui-danger, #d92d20);
  --ui-dm-danger-glow: color-mix(in srgb, var(--aui-red, #f04438) 8%, transparent);
  --ui-dm-shadow: var(--aui-shadow-popover, 0 0 0 1px rgba(0, 0, 0, 0.06), 0 18px 40px -12px rgba(0, 0, 0, 0.18), 0 4px 12px -4px rgba(0, 0, 0, 0.06));
  --ui-dm-focus: var(--aui-focus, rgba(0, 96, 226, 0.7));
  --ui-dm-ease: var(--aui-ease, cubic-bezier(0.22, 1, 0.36, 1));
  --ui-dm-radius: calc(var(--aui-radius-lg, 10px) + 4px);
  --ui-dm-row-radius: calc(var(--aui-radius-sm, 5px) + 4px);

  position: relative;
  display: inline-flex;
  min-width: 0;
}

/* The menu: a white card in the top layer, a 1px edge and a deeper drop */
.ui-dm__panel {
  position: fixed;
  inset: auto;
  z-index: 1000;
  display: flex;
  flex-direction: column;
  box-sizing: border-box;
  min-width: 180px;
  /* Fits its content up to 320px – long items shorten with … (full text on hover) instead of stretching it; the width prop lifts the cap */
  max-width: min(320px, calc(100vw - 16px));
  max-height: calc(100vh - 16px);
  margin: 0;
  padding: 5px;
  border: 0;
  border-radius: var(--ui-dm-radius);
  background: var(--ui-dm-surface);
  box-shadow: var(--ui-dm-shadow);
  color: var(--ui-dm-ink);
  font-family: var(--aui-font, "Inter", "InterVariable", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
  font-size: 13.5px;
  line-height: 20px;
  font-weight: 400;
  text-align: start;
  overflow: visible;
  -webkit-font-smoothing: antialiased;
  transform-origin: top left;
  animation: ui-dm-in 220ms var(--ui-dm-ease) both;
}
.ui-dm__panel::backdrop { display: none; }
.ui-dm__panel[data-align="end"] { transform-origin: top right; }
.ui-dm__panel[data-side="top"] { transform-origin: bottom left; animation-name: ui-dm-in-up; }
.ui-dm__panel[data-side="top"][data-align="end"] { transform-origin: bottom right; }
.ui-dm__panel[data-side="right"] { transform-origin: top left; animation-name: ui-dm-in-side; animation-duration: 160ms; }
.ui-dm__panel[data-side="left"] { transform-origin: top right; animation-name: ui-dm-in-side; animation-duration: 160ms; }

.ui-dm__title { display: block; flex: none; padding: 7px 10px 5px; font-size: 12px; line-height: 16px; font-weight: 500; color: var(--ui-dm-icon); }

/* The rows; a long menu scrolls inside the card */
.ui-dm__list {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  align-content: start;
  gap: 1px;
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
}
.ui-dm__list:focus { outline: none; }

/* One soft highlight that glides between the rows */
.ui-dm__glow {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  border-radius: var(--ui-dm-row-radius);
  background: var(--ui-dm-glow);
  pointer-events: none;
  transition: transform 180ms var(--ui-dm-ease), height 180ms var(--ui-dm-ease), background-color 120ms ease;
}
.ui-dm__glow[data-danger] { background: var(--ui-dm-danger-glow); }

.ui-dm__item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 9px;
  box-sizing: border-box;
  min-width: 0;
  min-height: 34px;
  padding: 0 10px;
  border-radius: var(--ui-dm-row-radius);
  color: var(--ui-dm-text);
  white-space: nowrap;
  cursor: pointer;
  user-select: none;
  -webkit-tap-highlight-color: transparent;
  transition: color 120ms ease;
}
.ui-dm__item[data-rich] { min-height: 46px; padding: 7px 10px; }
.ui-dm__item:focus { outline: none; color: var(--ui-dm-ink); }
.ui-dm__item:focus-visible { outline: 2px solid var(--ui-dm-focus); outline-offset: -2px; }
/* The item whose submenu is open keeps a highlight while the focus is in the submenu */
.ui-dm__item[data-open] { color: var(--ui-dm-ink); }
.ui-dm__item[data-open]:not(:focus) { background: var(--ui-dm-glow); }
.ui-dm__item[aria-checked="true"] { color: var(--ui-dm-ink); font-weight: 500; }
.ui-dm__item[data-danger], .ui-dm__item[data-danger]:focus { color: var(--ui-dm-danger); }
.ui-dm__item[aria-disabled="true"] { color: var(--ui-dm-faint); cursor: default; }

.ui-dm__icon { display: grid; flex: none; place-items: center; width: 16px; height: 16px; color: var(--ui-dm-icon); transition: color 120ms ease; }
.ui-dm__icon > svg { display: block; width: 16px; height: 16px; }
.ui-dm__icon[data-logo] > svg, .ui-dm__icon[data-logo] > img { width: 14px; height: 14px; }
.ui-dm__item:focus .ui-dm__icon:not([data-logo]), .ui-dm__item[data-open] .ui-dm__icon:not([data-logo]) { color: var(--ui-dm-ink); }
.ui-dm__item[data-danger] .ui-dm__icon { color: var(--ui-dm-danger); }
.ui-dm__item[aria-disabled="true"] .ui-dm__icon { opacity: 0.5; color: var(--ui-dm-icon); }

/* Long names stay on one line – the full name on hover */
.ui-dm__label { display: grid; flex: 1; gap: 1px; min-width: 0; }
.ui-dm__text, .ui-dm__desc { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.ui-dm__desc { font-size: 12.5px; line-height: 17px; font-weight: 400; color: var(--ui-dm-icon); }

.ui-dm__kbd { flex: none; padding-left: 16px; font: inherit; font-size: 12px; font-weight: 400; letter-spacing: 0.04em; color: var(--ui-dm-faint); }
.ui-dm__more, .ui-dm__check { display: grid; flex: none; place-items: center; width: 14px; height: 14px; }
.ui-dm__more { color: var(--ui-dm-faint); }
.ui-dm__check { color: var(--ui-dm-ink); }
.ui-dm__more > svg, .ui-dm__check > svg { display: block; width: 14px; height: 14px; }
.ui-dm__tick { stroke-dasharray: 1; animation: ui-dm-draw 280ms 40ms var(--ui-dm-ease) both; }

.ui-dm__sep { display: block; height: 1px; margin: 5px 4px; background: var(--ui-dm-line); }
.ui-dm__empty { display: block; padding: 6px 8px; color: var(--ui-dm-faint); }

@keyframes ui-dm-in { from { opacity: 0; transform: scale(0.96) translateY(-4px); } }
@keyframes ui-dm-in-up { from { opacity: 0; transform: scale(0.96) translateY(4px); } }
@keyframes ui-dm-in-side { from { opacity: 0; transform: scale(0.98); } }
@keyframes ui-dm-draw { from { stroke-dashoffset: 1; } to { stroke-dashoffset: 0; } }

/* Touch screens: rows a finger can hit */
@media (pointer: coarse) {
  .ui-dm__item { min-height: 40px; }
  .ui-dm__item[data-rich] { min-height: 48px; }
}

@media (prefers-reduced-motion: reduce) {
  .ui-dm__panel, .ui-dm__tick { animation-duration: 1ms; }
  .ui-dm__glow, .ui-dm__item, .ui-dm__icon { transition-duration: 1ms; }
}

/* Dark mode: follows a .dark class or data-theme="dark" on any ancestor, e.g. <html> */
:where(.dark, [data-theme="dark"]) .ui-dm {
  --ui-dm-surface: var(--aui-overlay, var(--aui-surface, #19191b));
  --ui-dm-ink: var(--aui-ink, #ededed);
  --ui-dm-text: var(--aui-ink, #e4e4e7);
  --ui-dm-icon: var(--aui-muted, #8b8b92);
  --ui-dm-faint: var(--aui-placeholder, #5c5c63);
  --ui-dm-line: var(--aui-border, #2a2a2e);
  --ui-dm-glow: #26262a;
  --ui-dm-danger: var(--aui-danger, #ff8a7a);
  --ui-dm-danger-glow: color-mix(in srgb, var(--aui-red, #ff6b5f) 14%, transparent);
  --ui-dm-shadow: var(--aui-shadow-popover, 0 0 0 1px rgba(255, 255, 255, 0.06), 0 18px 40px -12px rgba(0, 0, 0, 0.6));
  --ui-dm-focus: var(--aui-focus, rgba(77, 141, 255, 0.8));
  color-scheme: dark;
}
`;function xe({options:e,value:t,defaultValue:n,onChange:r,size:i=`md`,variant:a=`tray`,fullWidth:o=!1,kind:s=`radio`,disabled:c=!1,"aria-label":l,"aria-labelledby":u,className:d}){let f=(0,W.useMemo)(()=>{let t=new Set;return(Array.isArray(e)?e:[]).filter(e=>!e||e.value==null||t.has(String(e.value))?!1:(t.add(String(e.value)),!0))},[e]),p=i===`sm`||i===`lg`?i:`md`,m=a===`underline`?a:`tray`,[h,g]=(0,W.useState)(()=>n??f.find(e=>!e.disabled)?.value),_=t===void 0?h:t,v=(0,W.useRef)(null),y=(0,W.useRef)(null),b=(0,W.useRef)(null),x=(0,W.useRef)(null),S=(0,W.useRef)(_);S.current=_;let C=(0,W.useRef)(!1),w=(0,W.useRef)(0),T=(0,W.useRef)(void 0),E=(0,W.useRef)(null),D=()=>Array.from(b.current?.querySelectorAll(`:scope > .ui-seg__opt`)??[]),O=f.findIndex(e=>e.value===_),k=O>=0?O:f.findIndex(e=>!e.disabled),A=e=>{let n=f.find(t=>t.value===e);!n||n.disabled||c||e===S.current||(S.current=e,t===void 0&&g(e),r?.(e))},j=()=>{let e=D();if(!e.length||!b.current)return;let t=getComputedStyle(e[0]),n=parseFloat(t.paddingLeft)+parseFloat(t.paddingRight),r=e.map(e=>e.firstElementChild.offsetWidth+n);o?(b.current.style.setProperty(`--ui-seg-min`,`${Math.max(...r)}px`),e.forEach(e=>e.style.width=``)):e.forEach((e,t)=>e.style.width=`${r[t]}px`)},M=e=>{let t=b.current,n=x.current;if(!t||!n)return;let r=t.querySelector(`:scope > .ui-seg__opt[data-active]`);if(!r||!r.offsetWidth){n.style.opacity=`0`;return}let i=r.offsetLeft,a=r.offsetWidth;if(m===`underline`){let e=r.firstElementChild;i+=e.offsetLeft,a=e.offsetWidth}let o=!n.dataset.ready||!e&&!C.current,s=parseFloat(n.style.left)||0;!o&&i!==s&&(n.dataset.dir=i>s?`right`:`left`),o&&(n.style.transition=`none`),n.style.opacity=`1`,n.style.left=`${i}px`,n.style.right=`${t.clientWidth-i-a}px`,o&&(n.dataset.ready=`1`,n.offsetWidth,n.style.transition=``)},N=()=>{let e=y.current;if(!e)return;let t=e.scrollWidth-e.clientWidth;v.current?.toggleAttribute(`data-overflow`,t>1),e.style.setProperty(`--ui-seg-fade-l`,e.scrollLeft>1?`24px`:`0px`),e.style.setProperty(`--ui-seg-fade-r`,e.scrollLeft<t-1?`24px`:`0px`)},P=e=>{let t=y.current,n=b.current,r=n?.querySelector(`:scope > .ui-seg__opt[data-active]`);if(!t||!n||!r||t.scrollWidth<=t.clientWidth+1)return;let i=n.offsetLeft+r.offsetLeft-(t.clientWidth-r.offsetWidth)/2;t.scrollTo({left:Math.max(0,i),behavior:e?`smooth`:`auto`})};(0,W.useLayoutEffect)(()=>{let e=b.current,t=y.current;if(!e||!t)return;let n=()=>{j(),M(!1),N()};n();let r=requestAnimationFrame(()=>v.current?.setAttribute(`data-ready`,``)),i=0,a=new ResizeObserver(()=>{cancelAnimationFrame(i),i=requestAnimationFrame(n)});return a.observe(t),a.observe(e),e.querySelectorAll(`.ui-seg__opt, .ui-seg__content`).forEach(e=>a.observe(e)),()=>{a.disconnect(),cancelAnimationFrame(i),cancelAnimationFrame(r)}},[f.length,o,m,p]),(0,W.useLayoutEffect)(()=>{if(T.current===_)return;let e=T.current===void 0;T.current=_,e||(C.current=!0,clearTimeout(w.current),w.current=window.setTimeout(()=>C.current=!1,440)),M(!e),P(!e);let t=b.current;!e&&t&&t.contains(document.activeElement)&&D()[O]?.focus({preventScroll:!0})},[_]),(0,W.useEffect)(()=>()=>clearTimeout(w.current),[]);let ee=e=>{let t=f.filter(e=>!e.disabled);if(!t.length||c)return;let n=s===`radio`?[`ArrowLeft`,`ArrowUp`]:[`ArrowLeft`],r=s===`radio`?[`ArrowRight`,`ArrowDown`]:[`ArrowRight`],i=t.findIndex(e=>e.value===S.current),a;n.includes(e.key)?a=t[(i-1+t.length)%t.length]:r.includes(e.key)?a=t[(i+1)%t.length]:e.key===`Home`?a=t[0]:e.key===`End`&&(a=t[t.length-1]),a&&(e.preventDefault(),A(a.value),D()[f.indexOf(a)]?.focus())},F=e=>{let t=-1,n=1/0;return D().forEach((r,i)=>{let a=r.getBoundingClientRect(),o=e<a.left?a.left-e:e>a.right?e-a.right:0;o<n&&(n=o,t=i)}),f[t]},I=()=>{E.current=null,v.current?.removeAttribute(`data-pressed`)},L=e=>{if(c||e.button!==0)return;let t=F(e.clientX);if(!t||t.disabled)return;let n=e.pointerType===`touch`,r=!n||t.value===S.current;if(E.current={id:e.pointerId,touch:n,drag:r,x:e.clientX,moved:!1},r&&v.current?.setAttribute(`data-pressed`,``),!n){A(t.value);try{e.currentTarget.setPointerCapture(e.pointerId)}catch{}}},te=e=>{let t=E.current;if(!t||t.id!==e.pointerId||!t.moved&&Math.abs(e.clientX-t.x)<(t.touch?8:3)||(t.moved=!0,!t.drag))return;let n=F(e.clientX);n&&!n.disabled&&A(n.value)},ne=e=>{let t=E.current;if(t&&t.id===e.pointerId){if(t.touch&&!t.moved){let t=F(e.clientX);t&&A(t.value)}I()}},R=s===`tabs`;return(0,G.jsxs)(`div`,{ref:v,className:[`ui-seg`,d].filter(Boolean).join(` `),"data-size":p,"data-variant":m,"data-full":o||void 0,"data-disabled":c||void 0,children:[(0,G.jsx)(`style`,{href:`ui-segmented-control`,precedence:`default`,children:Ce}),(0,G.jsx)(`div`,{ref:y,className:`ui-seg__scroller`,onScroll:N,children:(0,G.jsxs)(`div`,{ref:b,className:`ui-seg__track`,role:R?`tablist`:`radiogroup`,"aria-label":l,"aria-labelledby":u,"aria-disabled":c||void 0,"aria-orientation":R?`horizontal`:void 0,onKeyDown:ee,onPointerDown:L,onPointerMove:te,onPointerUp:ne,onPointerCancel:I,onLostPointerCapture:I,children:[(0,G.jsx)(`span`,{ref:x,className:`ui-seg__pill`,"aria-hidden":`true`}),f.map((e,t)=>{let n=t===O,r=e.label??(e.icon?null:String(e.value)),i=Se(e.count);return(0,G.jsx)(`button`,{type:`button`,className:`ui-seg__opt`,role:R?`tab`:`radio`,"aria-checked":R?void 0:n,"aria-selected":R?n:void 0,"aria-controls":R?e.controls:void 0,"aria-label":e.ariaLabel,"data-active":n||void 0,disabled:e.disabled||c,tabIndex:t===k?0:-1,onClick:()=>A(e.value),children:(0,G.jsxs)(`span`,{className:`ui-seg__content`,children:[e.icon&&(0,G.jsx)(`span`,{className:`ui-seg__icon`,onErrorCapture:e=>e.target.style.visibility=`hidden`,children:e.icon}),r!=null&&(0,G.jsxs)(`span`,{className:`ui-seg__label`,dir:`auto`,children:[(0,G.jsx)(`span`,{className:`ui-seg__text`,children:r}),(0,G.jsx)(`span`,{className:`ui-seg__text ui-seg__text-bold`,"aria-hidden":`true`,children:r})]}),i!=null&&i!==``&&(0,G.jsx)(`span`,{className:`ui-seg__count`,children:i},String(i)),e.badge!=null&&(0,G.jsx)(`span`,{className:`ui-seg__badge`,children:e.badge})]})},String(e.value))})]})})]})}var Se=e=>typeof e==`number`?Number.isFinite(e)?e.toLocaleString(`en-US`):null:e,Ce=`
/* Animatable custom properties: the equal segment width and the soft edges glide too */
@property --ui-seg-min { syntax: "<length>"; inherits: true; initial-value: 0px; }
@property --ui-seg-fade-l { syntax: "<length>"; inherits: false; initial-value: 0px; }
@property --ui-seg-fade-r { syntax: "<length>"; inherits: false; initial-value: 0px; }

.ui-seg {
  --ui-seg-tray: var(--aui-subtle, #f0f0f0);
  --ui-seg-pill: var(--aui-surface, #ffffff);
  --ui-seg-line: var(--aui-border, #ececec);
  --ui-seg-ink: var(--aui-ink, #171717);
  --ui-seg-text: var(--aui-ink, #404040);
  --ui-seg-soft: var(--aui-muted, #737373);
  --ui-seg-muted: var(--aui-muted, #8f8f8f);
  --ui-seg-count: rgba(0, 0, 0, 0.06);
  --ui-seg-accent: var(--aui-blue, #4fb0fe);
  --ui-seg-accent-soft: color-mix(in srgb, var(--aui-blue, #0190fe) 10%, transparent);
  --ui-seg-pill-shadow: 0 0 0 0.5px rgba(0, 0, 0, 0.08), 0 1px 2px rgba(0, 0, 0, 0.08), 0 2px 8px -2px rgba(0, 0, 0, 0.06);
  --ui-seg-focus: var(--aui-focus, rgba(0, 96, 226, 0.7));
  --ui-seg-ease: var(--aui-ease, cubic-bezier(0.22, 1, 0.36, 1));
  /* Size: md */
  --ui-seg-h: 30px;
  --ui-seg-px: 12px;
  --ui-seg-fs: 13.5px;
  --ui-seg-r: calc(var(--aui-radius, 10px) + 1px);
  --ui-seg-pad: 3px;
  --ui-seg-icon: 15px;
  --ui-seg-gap: 20px;
  box-sizing: border-box;
  display: inline-flex;
  max-width: 100%;
  min-width: 0;
  vertical-align: middle;
  border-radius: var(--ui-seg-r);
  background: var(--ui-seg-tray);
  font-family: var(--aui-font, "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
  font-size: var(--ui-seg-fs);
  line-height: 1;
  color: var(--ui-seg-soft);
  -webkit-font-smoothing: antialiased;
}
.ui-seg[data-size="sm"] { --ui-seg-h: 26px; --ui-seg-px: 10px; --ui-seg-fs: 12.5px; --ui-seg-r: calc(var(--aui-radius, 10px) - 1px); --ui-seg-pad: 2px; --ui-seg-icon: 14px; --ui-seg-gap: 16px; }
.ui-seg[data-size="lg"] { --ui-seg-h: 36px; --ui-seg-px: 16px; --ui-seg-fs: 14px; --ui-seg-r: calc(var(--aui-radius, 10px) + 3px); --ui-seg-pad: 4px; --ui-seg-icon: 16px; --ui-seg-gap: 24px; }
.ui-seg[data-full] { display: flex; width: 100%; }
.ui-seg[data-disabled] { opacity: 0.5; pointer-events: none; }
.ui-seg *, .ui-seg *::before, .ui-seg *::after { box-sizing: border-box; }
:where(.ui-seg) button { margin: 0; border: 0; background: none; font: inherit; color: inherit; cursor: pointer; }
:where(.ui-seg) svg { display: block; flex: none; }

/* Scrolls sideways only when it doesn't fit; the padding keeps focus rings from being cut off */
.ui-seg__scroller {
  position: relative;
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  overflow-y: hidden;
  padding: var(--ui-seg-pad);
  border-radius: inherit;
  overscroll-behavior-x: contain;
  scrollbar-width: none;
  -webkit-mask-image: linear-gradient(to right, transparent, #000 var(--ui-seg-fade-l), #000 calc(100% - var(--ui-seg-fade-r)), transparent);
  mask-image: linear-gradient(to right, transparent, #000 var(--ui-seg-fade-l), #000 calc(100% - var(--ui-seg-fade-r)), transparent);
  transition: --ui-seg-fade-l 200ms ease, --ui-seg-fade-r 200ms ease;
}
.ui-seg__scroller::-webkit-scrollbar { display: none; }

.ui-seg__track {
  position: relative;
  display: flex;
  width: max-content;
  min-width: 100%;
  /* Horizontal drags move the pill; vertical ones still scroll the page */
  touch-action: pan-y;
  -webkit-user-select: none;
  user-select: none;
  -webkit-tap-highlight-color: transparent;
}
/* When it scrolls, swipes scroll it instead of dragging the pill */
.ui-seg[data-overflow] .ui-seg__track { touch-action: pan-x pan-y; }
/* Equal segments, each as wide as the widest one needs */
.ui-seg[data-full] .ui-seg__track { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(var(--ui-seg-min), 1fr); }
.ui-seg[data-ready] .ui-seg__track { transition: --ui-seg-min 320ms var(--ui-seg-ease); }

/* An option */
.ui-seg__opt {
  position: relative;
  z-index: 1;
  display: flex;
  flex: none;
  align-items: center;
  justify-content: center;
  height: var(--ui-seg-h);
  padding: 0 var(--ui-seg-px);
  overflow: clip;
  border-radius: calc(var(--ui-seg-r) - var(--ui-seg-pad));
  white-space: nowrap;
  transition: color 200ms ease;
}
.ui-seg[data-ready]:not([data-full]) .ui-seg__opt { transition: color 200ms ease, width 320ms var(--ui-seg-ease); }
.ui-seg__opt[data-active] { color: var(--ui-seg-ink); }
.ui-seg__opt:disabled { opacity: 0.4; cursor: not-allowed; }
.ui-seg__opt:focus-visible { outline: 2px solid var(--ui-seg-focus); outline-offset: -2px; }
@media (hover: hover) {
  .ui-seg__opt:not([data-active]):not(:disabled):hover { color: var(--ui-seg-text); }
}

.ui-seg__content { display: inline-flex; flex: none; align-items: center; gap: 6px; }
.ui-seg__icon { display: grid; place-items: center; width: var(--ui-seg-icon); height: var(--ui-seg-icon); }
.ui-seg__icon svg, .ui-seg__icon img { width: 100%; height: 100%; }
/* Images fill the tile without leaving it, whatever their shape */
.ui-seg__icon { overflow: hidden; }
.ui-seg__icon img { display: block; object-fit: contain; }

/* Regular and semibold copies of the label crossfade */
.ui-seg__label { display: grid; justify-items: center; }
.ui-seg__text { grid-area: 1 / 1; font-weight: 500; transition: opacity 200ms ease; }
.ui-seg__text-bold { font-weight: 600; opacity: 0; }
.ui-seg__opt[data-active] .ui-seg__text { opacity: 0; }
.ui-seg__opt[data-active] .ui-seg__text-bold { opacity: 1; }

.ui-seg__count {
  display: inline-grid;
  place-items: center;
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border-radius: 9px;
  background: var(--ui-seg-count);
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--ui-seg-text);
  animation: ui-seg-in 260ms var(--ui-seg-ease) both;
}
.ui-seg[data-size="sm"] .ui-seg__count { min-width: 16px; height: 16px; padding: 0 4px; font-size: 10.5px; }
.ui-seg__badge {
  display: inline-flex;
  align-items: center;
  height: 18px;
  padding: 0 6px;
  border-radius: calc(var(--aui-radius-sm, 7px) - 1px);
  background: var(--ui-seg-accent-soft);
  font-size: 11px;
  font-weight: 500;
  color: var(--ui-seg-accent);
}

/* The indicator: left and right edges glide separately – the one facing the target leads, so it stretches and settles */
.ui-seg__pill {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 0;
  right: 100%;
  z-index: 0;
  border-radius: calc(var(--ui-seg-r) - var(--ui-seg-pad));
  background: var(--ui-seg-pill);
  box-shadow: var(--ui-seg-pill-shadow);
  opacity: 0;
  pointer-events: none;
  transition: left 380ms var(--ui-seg-ease), right 380ms var(--ui-seg-ease), scale 200ms var(--ui-seg-ease), opacity 160ms ease;
}
.ui-seg__pill[data-dir="right"] { transition-duration: 400ms, 270ms, 200ms, 160ms; }
.ui-seg__pill[data-dir="left"] { transition-duration: 270ms, 400ms, 200ms, 160ms; }
/* Press feedback: the pill gives a little while held or dragged */
.ui-seg[data-pressed]:not([data-variant="underline"]) .ui-seg__pill { scale: 0.97; }

/* Underline variant: text tabs on a hairline */
.ui-seg[data-variant="underline"] { --ui-seg-px: 2px; border-radius: 0; background: none; box-shadow: inset 0 -1px 0 var(--ui-seg-line); }
.ui-seg[data-variant="underline"] .ui-seg__scroller { padding: 0; }
.ui-seg[data-variant="underline"]:not([data-full]) .ui-seg__track { gap: var(--ui-seg-gap); }
.ui-seg[data-variant="underline"][data-full] { --ui-seg-px: 10px; }
.ui-seg[data-variant="underline"] .ui-seg__opt { height: calc(var(--ui-seg-h) + 6px); border-radius: 6px; }
.ui-seg[data-variant="underline"] .ui-seg__opt:focus-visible { outline-offset: -2px; }
.ui-seg[data-variant="underline"] .ui-seg__pill { top: auto; height: 2px; border-radius: 2px 2px 0 0; background: var(--ui-seg-ink); box-shadow: none; }

@keyframes ui-seg-in { from { opacity: 0; transform: translateY(3px); filter: blur(2px); } to { opacity: 1; transform: none; filter: none; } }

/* Touch screens: every option at least 40px tall */
@media (hover: none) and (pointer: coarse) {
  .ui-seg[data-size] { --ui-seg-h: 40px; }
  .ui-seg[data-size="lg"] { --ui-seg-h: 44px; }
  .ui-seg[data-variant="underline"] .ui-seg__opt { height: var(--ui-seg-h); }
}
@media (prefers-reduced-motion: reduce) {
  .ui-seg *, .ui-seg *::before, .ui-seg *::after { animation: none !important; transition: none !important; }
}

/* Dark mode: follows a .dark class or data-theme="dark" on any ancestor, e.g. <html> */
:where(.dark, [data-theme="dark"]) .ui-seg {
  --ui-seg-tray: var(--aui-subtle, #111113);
  --ui-seg-pill: var(--aui-surface, #26262a);
  --ui-seg-line: var(--aui-border, #2a2a2e);
  --ui-seg-ink: var(--aui-ink, #ededed);
  --ui-seg-text: var(--aui-ink, #c8c8cc);
  --ui-seg-soft: var(--aui-muted, #8b8b92);
  --ui-seg-muted: var(--aui-muted, #8b8b92);
  --ui-seg-count: rgba(255, 255, 255, 0.08);
  --ui-seg-accent: var(--aui-blue, #4fb0fe);
  --ui-seg-accent-soft: color-mix(in srgb, var(--aui-blue, #4fb0fe) 14%, transparent);
  --ui-seg-pill-shadow: 0 0 0 1px rgba(255, 255, 255, 0.06), 0 1px 2px rgba(0, 0, 0, 0.4);
  --ui-seg-focus: var(--aui-focus, rgba(77, 141, 255, 0.8));
}
`;function we({label:e,description:t,placement:n=`start`,size:r=`md`,className:i,id:a,disabled:o,ref:s,"aria-describedby":c,...l}){let u=(0,W.useId)(),d=a??`${u}-input`,f=`${u}-desc`;return(0,G.jsxs)(`div`,{className:[`ui-sw`,i].filter(Boolean).join(` `),"data-placement":n===`end`?`end`:`start`,"data-size":r===`sm`?`sm`:`md`,"data-disabled":o||void 0,children:[(0,G.jsx)(`style`,{href:`ui-switch`,precedence:`default`,children:Te}),(0,G.jsxs)(`label`,{className:`ui-sw__row`,htmlFor:d,children:[(0,G.jsxs)(`span`,{className:`ui-sw__control`,children:[(0,G.jsx)(`input`,{...l,ref:s,id:d,type:`checkbox`,role:`switch`,className:`ui-sw__input`,disabled:o,"aria-describedby":[c,t?f:null].filter(Boolean).join(` `)||void 0}),(0,G.jsx)(`span`,{className:`ui-sw__track`,"aria-hidden":`true`,children:(0,G.jsx)(`span`,{className:`ui-sw__thumb`})})]}),(e!=null||t!=null)&&(0,G.jsxs)(`span`,{className:`ui-sw__text`,children:[e!=null&&(0,G.jsx)(`span`,{className:`ui-sw__label`,children:e}),t!=null&&(0,G.jsx)(`span`,{className:`ui-sw__desc`,id:f,children:t})]})]})]})}var Te=`
/* Colors and motion as variables – override them on .ui-sw (see Theming in the docs) */
.ui-sw {
  --ui-sw-ink: var(--aui-ink, #171717);
  --ui-sw-subtle: var(--aui-muted, #8f8f8f);
  --ui-sw-off: #e2e2e2;
  --ui-sw-off-hover: #d4d4d8;
  --ui-sw-on: var(--aui-primary, #171717);
  --ui-sw-on-hover: #2e2e2e;
  --ui-sw-thumb: #ffffff;
  --ui-sw-thumb-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
  --ui-sw-focus: var(--aui-focus, rgba(0, 96, 226, 0.7));
  --ui-sw-ease: cubic-bezier(0.22, 1, 0.36, 1);

  /* The track: --w × --h, the thumb --h minus 4px */
  --w: 32px;
  --h: 20px;

  min-width: 0;
  font-family: var(--aui-font, "Inter", "InterVariable", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
  font-size: 13.5px;
  line-height: 20px;
  color: var(--ui-sw-ink);
  -webkit-font-smoothing: antialiased;
}
.ui-sw[data-size="sm"] { --w: 26px; --h: 16px; }

.ui-sw__row { display: flex; align-items: flex-start; gap: 10px; min-width: 0; cursor: pointer; -webkit-tap-highlight-color: transparent; }
/* At the end: the text first, the switch on the far right */
.ui-sw[data-placement="end"] .ui-sw__row { flex-direction: row-reverse; justify-content: space-between; gap: 16px; }
.ui-sw[data-disabled] .ui-sw__row { cursor: not-allowed; opacity: 0.5; }

/* The switch sits on the first line of the label, centered on it */
.ui-sw__control { position: relative; display: grid; flex: none; place-items: center; height: max(var(--h), 20px); }
.ui-sw__input { position: absolute; inset: -6px; width: calc(100% + 12px); height: calc(100% + 12px); margin: 0; opacity: 0; cursor: inherit; }
.ui-sw__track {
  position: relative;
  display: block;
  width: var(--w);
  height: var(--h);
  border-radius: 999px;
  background: var(--ui-sw-off);
  pointer-events: none;
  transition: background-color 200ms ease;
}
.ui-sw__thumb {
  position: absolute;
  top: 2px;
  left: 2px;
  width: calc(var(--h) - 4px);
  height: calc(var(--h) - 4px);
  border-radius: 999px;
  background: var(--ui-sw-thumb);
  box-shadow: var(--ui-sw-thumb-shadow);
  transition: transform 260ms var(--ui-sw-ease), width 160ms var(--ui-sw-ease);
}
.ui-sw__row:hover .ui-sw__input:not(:disabled):not(:checked) + .ui-sw__track { background: var(--ui-sw-off-hover); }
.ui-sw__input:checked + .ui-sw__track { background: var(--ui-sw-on); }
.ui-sw__row:hover .ui-sw__input:not(:disabled):checked + .ui-sw__track { background: var(--ui-sw-on-hover); }
.ui-sw__input:checked + .ui-sw__track .ui-sw__thumb { transform: translateX(calc(var(--w) - var(--h))); }
/* Pressed: the thumb stretches toward where it's going */
.ui-sw__input:active:not(:disabled) + .ui-sw__track .ui-sw__thumb { width: calc(var(--h) + 1px); }
.ui-sw__input:active:not(:disabled):checked + .ui-sw__track .ui-sw__thumb { transform: translateX(calc(var(--w) - var(--h) - 5px)); }
.ui-sw__input:focus-visible + .ui-sw__track { outline: 2px solid var(--ui-sw-focus); outline-offset: 2px; }

.ui-sw__text { display: grid; flex: 1; min-width: 0; }
.ui-sw__label { color: var(--ui-sw-ink); overflow-wrap: anywhere; }
.ui-sw__desc { font-size: 12.5px; line-height: 17px; color: var(--ui-sw-subtle); overflow-wrap: anywhere; }

/* Touch screens: a bigger switch and 15px text */
@media (pointer: coarse) {
  .ui-sw { --w: 40px; --h: 24px; font-size: 15px; line-height: 22px; }
  .ui-sw[data-size="sm"] { --w: 34px; --h: 20px; }
  .ui-sw__control { height: max(var(--h), 22px); }
}

@media (prefers-reduced-motion: reduce) {
  .ui-sw__track, .ui-sw__thumb { transition-duration: 1ms; }
}

/* Dark mode: follows a .dark class or data-theme="dark" on any ancestor, e.g. <html> */
:where(.dark, [data-theme="dark"]) .ui-sw {
  --ui-sw-ink: var(--aui-ink, #ededed);
  --ui-sw-subtle: var(--aui-muted, #8b8b92);
  --ui-sw-off: #3a3a3f;
  --ui-sw-off-hover: #46464c;
  --ui-sw-on: var(--aui-primary, #ededed);
  --ui-sw-on-hover: #d4d4d8;
  --ui-sw-thumb: #ffffff;
  --ui-sw-focus: var(--aui-focus, rgba(77, 141, 255, 0.8));
}
:where(.dark, [data-theme="dark"]) .ui-sw__input:checked + .ui-sw__track .ui-sw__thumb { background: #161618; box-shadow: none; }
`,Ee=e=>e.src===`page`||e.src===`post`,De={video:t(`视频`),audio:t(`声音`),image:t(`图片`)},Oe=1080,ke=e=>e?a(`约{size}`,{size:l(e)}):``;function Ae(e){if(e.hls&&e.variants&&e.variants.length>1){let t=e.variants.findIndex(e=>!e.h||e.h<=Oe),n=e.variants.map((e,n)=>({ch:{vi:n},label:e.p,size:ke(e.bytes),rec:n===t}));return n.push({ch:{q:`audio`},label:a(`只要声音`),size:``}),n}if(Ee(e)){let t=[];for(let n of e.probe?.qualities??[])n.height&&!t.some(e=>e.height===n.height)&&t.push(n);if(!t.length)return[{ch:{q:`best`},label:a(`最清晰`),size:``,rec:!0},{ch:{q:`720p`},label:`720p`,size:``},{ch:{q:`480p`},label:`480p`,size:``},{ch:{q:`audio`},label:a(`只要声音`),size:``}];let n=[t[0]];for(let e of[1080,720,480]){let r=t.find(t=>(t.height??0)<=e);r&&!n.includes(r)&&n.length<4&&n.push(r)}let r=n.findIndex(e=>(e.height??0)<=Oe);r<0&&(r=0);let i=n.map((e,t)=>({ch:t?{q:`${e.height}p`}:{q:`best`},label:e.label||`${e.height}p`,size:ke(e.bytes),rec:t===r}));return i.push({ch:{q:`audio`},label:a(`只要声音`),size:ke(e.probe?.audio)}),i}return[]}var je=(e,t)=>!!e&&!!t&&e.q===t.q&&e.vi===t.vi&&e.uri===t.uri;function Me(e,t,n,r){if(!t.length)return-1;let i=n[e.id]??(r&&Ee(e)?{q:r}:null),a=i?t.findIndex(e=>je(e.ch,i)):-1;if(a>=0)return a;let o=t.findIndex(e=>e.rec);return o>=0?o:0}function Ne(e,t,n,r,i=!1){let o=t[e.id];if(o){let e=n[o.job];if(!e)return{k:`run`,p:0,busy:!0,text:a(i?`正在交给服务器…`:`正在交给 Captae…`)};if(e.state===`done`)return{k:`done`,job:e};if(e.state===`failed`)return{k:`failed`,job:e};if(e.choose)return{k:`choose`,job:e};if(e.askDir)return{k:`run`,p:0,busy:!0,text:a(`在 Captae 里选保存位置`)};if(Pe(e))return{k:`rec`,job:e};if(e.rec&&(e.state===`run`||e.state===`queue`))return{k:`saving`,job:e};let t=e.size>0?Math.min(.99,e.got/e.size):0;return e.state===`queue`?{k:`run`,p:t,busy:!0,text:a(`排队中`)}:e.state===`pause`?{k:`run`,p:t,busy:!1,text:a(`已暂停`)}:e.phase===`probe`?{k:`run`,p:t,busy:!0,text:a(`正在读取信息`)}:e.phase===`merge`||e.phase===`post`?{k:`run`,p:t,busy:!0,text:a(`快好了，正在生成文件`)}:e.size>0?{k:`run`,p:t,busy:!1,text:a(`正在下载{pct}%`,{pct:Math.round(t*100)})}:{k:`run`,p:t,busy:!0,text:a(`正在下载`)}}let s=r[e.id];return s&&s.found?{k:`got`,check:s}:{k:`idle`}}function Pe(e){let t=e.rec;return!!t&&e.state===`run`&&e.phase===`dl`&&t.until==null&&!t.stopping}function Fe(e){let t=[e.now?a(`正在看`):a(De[e.kind])];e.kind===`image`&&e.dims&&t.push(`${e.dims[0]}×${e.dims[1]}`);let n=e.dur||(e.probe?.duration?x(e.probe.duration):``);return n&&t.push(n),t}function Ie(e){return Ee(e)||e.hls?``:ke(e.size)}function Le(e){return(e||``).replace(/\s*[-|–_]\s*(YouTube|哔哩哔哩.*|bilibili.*)$/i,``).trim()}function Re({label:e,hint:t,error:n,prefix:r,suffix:i,size:a=`md`,optional:o=!1,clearable:s=!1,copyable:c=!1,counter:l=!1,onClear:u,onKeyDown:d,className:f,inputClassName:p,id:m,type:h=`text`,value:g,defaultValue:_,onChange:v,disabled:y,readOnly:b,maxLength:x,ref:S,"aria-describedby":C,...w}){let T=(0,W.useId)(),E=m??`${T}-input`,D=`${T}-message`,O=`${T}-count`,k=(0,W.useRef)(null),[A,j]=(0,W.useState)(String(_??``)),M=g==null?A:String(g),N=h===`password`,[P,ee]=(0,W.useState)(!1),[F,I]=(0,W.useState)(!1),L=(0,W.useRef)(0);(0,W.useEffect)(()=>()=>window.clearTimeout(L.current),[]);let te=!!n||w[`aria-invalid`]===!0||w[`aria-invalid`]===`true`,ne=Z(n)?n:Z(t)?t:null,R=l&&typeof x==`number`,re=e==null&&!w[`aria-label`]&&!w[`aria-labelledby`]&&typeof w.placeholder==`string`?w.placeholder:void 0;(0,W.useEffect)(()=>{let e=k.current?.form;if(!e||g!==void 0)return;let t=()=>window.setTimeout(()=>j(k.current?.value??``));return e.addEventListener(`reset`,t),()=>e.removeEventListener(`reset`,t)},[g]);let z=s&&!y&&!b&&M.length>0,B=X.includes(a)?a:`md`,ie=()=>{let e=k.current;e&&(Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,`value`)?.set?.call(e,``),e.dispatchEvent(new Event(`input`,{bubbles:!0})),e.focus(),u?.())},ae=async()=>{try{await navigator.clipboard.writeText(M)}catch{k.current?.select();return}I(!0),window.clearTimeout(L.current),L.current=window.setTimeout(()=>I(!1),1600)};return(0,G.jsxs)(`div`,{className:[`ui-tf`,f].filter(Boolean).join(` `),"data-size":B,"data-invalid":te||void 0,"data-disabled":y||void 0,"data-readonly":b||void 0,children:[(0,G.jsx)(`style`,{href:`ui-text-field`,precedence:`default`,children:Ue}),e!=null&&(0,G.jsxs)(`div`,{className:`ui-tf__head`,children:[(0,G.jsx)(`label`,{className:`ui-tf__label`,htmlFor:E,children:e}),o&&(0,G.jsx)(`span`,{className:`ui-tf__optional`,children:`Optional`})]}),(0,G.jsxs)(`div`,{className:`ui-tf__box`,onPointerDown:e=>{e.target===k.current||e.target.closest(`button`)||(e.preventDefault(),k.current?.focus())},children:[r!=null&&(0,G.jsx)(`span`,{className:`ui-tf__affix`,"data-side":`start`,children:typeof r==`string`?(0,G.jsx)(`span`,{className:`ui-tf__affix-text`,children:r}):r}),(0,G.jsx)(`input`,{...w,ref:e=>{k.current=e,typeof S==`function`?S(e):S&&(S.current=e)},id:E,className:[`ui-tf__input`,p].filter(Boolean).join(` `),type:N&&P?`text`:h,value:g,defaultValue:_,disabled:y,readOnly:b,maxLength:x,"aria-label":w[`aria-label`]??re,"aria-invalid":te||void 0,"aria-describedby":[C,ne?D:null,R?O:null].filter(Boolean).join(` `)||void 0,dir:w.dir??`auto`,"data-revealed":N?P?`true`:`false`:void 0,onKeyDown:e=>{e.key===`Escape`&&z&&(e.preventDefault(),ie()),d?.(e)},onChange:e=>{g===void 0&&j(e.target.value),v?.(e)}}),i!=null&&(0,G.jsx)(`span`,{className:`ui-tf__affix`,"data-side":`end`,children:i}),z&&(0,G.jsx)(`button`,{type:`button`,className:`ui-tf__action`,"aria-label":`Clear`,tabIndex:-1,onClick:ie,children:(0,G.jsx)(ze,{})}),N&&!y&&(0,G.jsx)(`button`,{type:`button`,className:`ui-tf__action`,"aria-label":P?`Hide password`:`Show password`,"aria-pressed":P,onClick:()=>ee(e=>!e),children:(0,G.jsx)(`span`,{className:`ui-tf__swap`,children:P?(0,G.jsx)(Q,{}):(0,G.jsx)(Be,{})},P?`hide`:`show`)}),c&&(0,G.jsx)(`button`,{type:`button`,className:`ui-tf__action`,"data-copied":F||void 0,"aria-label":F?`Copied`:`Copy`,onClick:ae,disabled:y||!M,children:(0,G.jsx)(`span`,{className:`ui-tf__swap`,children:F?(0,G.jsx)(He,{}):(0,G.jsx)(Ve,{})},F?`done`:`copy`)}),c&&(0,G.jsx)(`span`,{className:`ui-tf__sr`,role:`status`,children:F?`Copied`:``})]}),(ne||R)&&(0,G.jsxs)(`div`,{className:`ui-tf__foot`,children:[(0,G.jsx)(`p`,{className:`ui-tf__message`,id:D,dir:`auto`,"aria-live":Z(n)?`polite`:void 0,children:ne},Z(n)?`error`:`hint`),R&&(0,G.jsxs)(`span`,{className:`ui-tf__count`,id:O,"data-full":M.length===x||void 0,"data-over":M.length>x||void 0,children:[M.length,`/`,x]})]})]})}var X=[`sm`,`md`,`lg`],Z=e=>e!=null&&typeof e!=`boolean`&&e!==``;function ze(){return(0,G.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`currentColor`,"aria-hidden":`true`,children:(0,G.jsx)(`path`,{d:`M12 2.25c-5.385 0-9.75 4.365-9.75 9.75s4.365 9.75 9.75 9.75 9.75-4.365 9.75-9.75S17.385 2.25 12 2.25Zm3.53 12.22a.75.75 0 1 1-1.06 1.06L12 13.06l-2.47 2.47a.75.75 0 0 1-1.06-1.06L10.94 12 8.47 9.53a.75.75 0 0 1 1.06-1.06L12 10.94l2.47-2.47a.75.75 0 1 1 1.06 1.06L13.06 12l2.47 2.47Z`})})}function Be(){return(0,G.jsxs)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.6`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:[(0,G.jsx)(`path`,{d:`M21.544 11.045C21.848 11.471 22 11.685 22 12c0 .316-.152.529-.456.955C20.178 14.871 16.689 19 12 19c-4.69 0-8.178-4.13-9.544-6.045C2.152 12.529 2 12.315 2 12c0-.316.152-.529.456-.955C3.822 9.129 7.311 5 12 5c4.69 0 8.178 4.13 9.544 6.045Z`}),(0,G.jsx)(`path`,{d:`M15 12a3 3 0 1 0-6 0 3 3 0 0 0 6 0Z`})]})}function Q(){return(0,G.jsxs)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.6`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:[(0,G.jsx)(`path`,{d:`M19.439 15.439c.996-.91 1.719-1.82 2.105-2.36.304-.426.456-.64.456-.955 0-.316-.152-.529-.456-.955C20.178 9.253 16.689 5.124 12 5.124c-.908 0-1.77.155-2.582.418M6.74 6.869c-2.09 1.267-3.6 3.083-4.284 4.04-.304.426-.456.64-.456.955 0 .316.152.529.456.955C3.822 14.735 7.311 18.864 12 18.864c2.008 0 3.786-.757 5.26-1.746`}),(0,G.jsx)(`path`,{d:`M9.858 10a2.98 2.98 0 0 0-.858 2.124 3 3 0 0 0 5.124 2.12M3 3l18 18`})]})}function Ve(){return(0,G.jsxs)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.6`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:[(0,G.jsx)(`path`,{d:`M9 15c0-2.828 0-4.243.879-5.121C10.757 9 12.172 9 15 9h1c2.828 0 4.243 0 5.121.879C22 10.757 22 12.172 22 15v1c0 2.828 0 4.243-.879 5.121C20.243 22 18.828 22 16 22h-1c-2.828 0-4.243 0-5.121-.879C9 20.243 9 18.828 9 16v-1Z`}),(0,G.jsx)(`path`,{d:`M17 9c-.003-2.957-.047-4.489-.908-5.538a4 4 0 0 0-.554-.554C14.43 2 12.788 2 9.5 2c-3.287 0-4.931 0-6.038.908a4 4 0 0 0-.554.554C2 4.57 2 6.212 2 9.5c0 3.287 0 4.931.908 6.038a4 4 0 0 0 .554.554c1.05.86 2.58.906 5.538.908`})]})}function He(){return(0,G.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.8`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,G.jsx)(`path`,{className:`ui-tf__check`,d:`M5 12.5 9.5 17 19 7`,pathLength:1})})}var Ue=`
/* Colors and motion as variables – override them on .ui-tf (see Theming in the docs) */
.ui-tf {
  --ui-tf-ink: var(--aui-ink, #171717);
  --ui-tf-text: #404040;
  --ui-tf-muted: var(--aui-muted, #8f8f8f);
  --ui-tf-faint: var(--aui-placeholder, #b5b5b5);
  --ui-tf-surface: var(--aui-surface, #ffffff);
  --ui-tf-line: var(--aui-border, #e6e6e8);
  --ui-tf-edge: var(--aui-border-strong, #d4d4d8);
  --ui-tf-edge-focus: var(--aui-border-strong, #b4b4bb);
  --ui-tf-wash: #f4f4f5;
  --ui-tf-readonly: #fafafa;
  --ui-tf-danger: var(--aui-danger, #c4320a);
  --ui-tf-danger-edge: #ff8a7a;
  --ui-tf-danger-edge-focus: #f04438;
  --ui-tf-danger-wash: color-mix(in srgb, var(--aui-red, #f04438) 4%, transparent);
  --ui-tf-success: var(--aui-success, #1e8a4f);
  --ui-tf-focus: var(--aui-focus, rgba(0, 96, 226, 0.7));
  --ui-tf-ease: cubic-bezier(0.22, 1, 0.36, 1);

  --h: 36px;
  --px: 12px;
  --fs: 13.5px;
  --radius: var(--aui-radius, 10px);

  display: flex;
  flex-direction: column;
  gap: 7px;
  min-width: 0;
  font-family: var(--aui-font, "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
  font-size: 13.5px;
  line-height: 20px;
  color: var(--ui-tf-ink);
  -webkit-font-smoothing: antialiased;
}
.ui-tf[data-size="sm"] { --h: 32px; --px: 10px; --fs: 13px; --radius: calc(var(--aui-radius, 10px) - 1px); }
.ui-tf[data-size="lg"] { --h: 40px; --px: 14px; --fs: 14px; --radius: calc(var(--aui-radius, 10px) + 2px); }
/* Touch screens: a comfortable tap height, and 16px text so iOS doesn't zoom in on focus */
@media (pointer: coarse) {
  .ui-tf { --fs: 16px; }
  .ui-tf[data-size="sm"] { --h: 36px; }
  .ui-tf[data-size="md"] { --h: 40px; }
  .ui-tf[data-size="lg"] { --h: 44px; }
}

.ui-tf__head { display: flex; align-items: baseline; gap: 6px; min-width: 0; padding: 0 2px; }
.ui-tf__label { min-width: 0; font-size: 13px; font-weight: 500; color: var(--ui-tf-ink); overflow-wrap: anywhere; cursor: default; }
.ui-tf__optional { flex: none; font-size: 12px; line-height: 16px; color: var(--ui-tf-muted); }

/* The box: white with a 1px gray edge; hover and focus only darken that edge */
.ui-tf__box {
  display: flex;
  align-items: center;
  gap: 6px;
  box-sizing: border-box;
  height: var(--h);
  min-width: 0;
  padding-block: 0;
  padding-inline: var(--px) calc(var(--px) - 6px);
  border-radius: var(--radius);
  background: var(--ui-tf-surface);
  box-shadow: 0 0 0 1px var(--ui-tf-line), 0 1px 2px rgba(0, 0, 0, 0.04);
  cursor: text;
  transition: box-shadow 160ms ease, background-color 160ms ease;
}
.ui-tf__box:not(:has(.ui-tf__action)) { padding-inline-end: var(--px); }
.ui-tf__box:hover { box-shadow: 0 0 0 1px var(--ui-tf-edge), 0 1px 2px rgba(0, 0, 0, 0.04); }
.ui-tf__box:focus-within { box-shadow: 0 0 0 1px var(--ui-tf-edge-focus), 0 1px 2px rgba(0, 0, 0, 0.04); }
.ui-tf[data-invalid] .ui-tf__box { background: var(--ui-tf-danger-wash); box-shadow: 0 0 0 1px var(--ui-tf-danger-edge), 0 1px 2px rgba(0, 0, 0, 0.04); animation: ui-tf-nudge 320ms var(--ui-tf-ease); }
.ui-tf[data-invalid] .ui-tf__box:focus-within { box-shadow: 0 0 0 1px var(--ui-tf-danger-edge-focus), 0 1px 2px rgba(0, 0, 0, 0.04); }
.ui-tf[data-readonly] .ui-tf__box { background: var(--ui-tf-readonly); box-shadow: 0 0 0 1px var(--ui-tf-line); cursor: default; }
.ui-tf[data-disabled] .ui-tf__box { background: var(--ui-tf-readonly); box-shadow: 0 0 0 1px var(--ui-tf-line); cursor: not-allowed; }
.ui-tf[data-disabled] { opacity: 0.55; }

.ui-tf__input {
  flex: 1;
  min-width: 0;
  height: 100%;
  margin: 0;
  padding: 0;
  border: 0;
  outline: 0;
  background: transparent;
  font: inherit;
  font-size: var(--fs);
  color: var(--ui-tf-ink);
  text-overflow: ellipsis;
  -webkit-appearance: none;
  appearance: none;
}
/* Next to a prefix or suffix the value keeps at least 6em – they shrink first */
.ui-tf__box:has(> .ui-tf__affix) .ui-tf__input { flex: 1 0 6em; min-width: 6em; }
.ui-tf__input::placeholder { color: var(--ui-tf-faint); opacity: 1; }
.ui-tf__input:disabled { cursor: not-allowed; }
.ui-tf__input[type="search"]::-webkit-search-cancel-button { display: none; }
.ui-tf__input[type="number"] { -moz-appearance: textfield; font-variant-numeric: tabular-nums; }
.ui-tf__input[type="number"]::-webkit-inner-spin-button,
.ui-tf__input[type="number"]::-webkit-outer-spin-button { -webkit-appearance: none; margin: 0; }
/* Revealing a password: the characters come out of a short blur */
.ui-tf__input[data-revealed] { animation: ui-tf-reveal 260ms var(--ui-tf-ease); }
.ui-tf__input[data-revealed="false"] { animation-name: ui-tf-reveal-hide; }

/* Prefix and suffix: quiet text or an icon inside the box */
.ui-tf__affix {
  display: inline-flex;
  flex: 0 1 auto;
  align-items: center;
  min-width: 0;
  max-width: 70%;
  font-size: var(--fs);
  color: var(--ui-tf-muted);
  white-space: nowrap;
  user-select: none;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ui-tf__affix[data-side="start"] { margin-inline-end: -6px; }
.ui-tf__affix[data-side="end"] { max-width: 40%; margin-inline-start: -6px; }
/* A long prefix loses its start: "…/workspaces/" stays next to the value */
.ui-tf__affix-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ui-tf__affix[data-side="start"]:dir(ltr) .ui-tf__affix-text { direction: rtl; text-align: left; }
.ui-tf__affix[data-side="start"]:dir(ltr) .ui-tf__affix-text::after { content: "\\200E"; }
.ui-tf__affix[data-side]:has(> svg) { margin: 0; color: var(--ui-tf-muted); }
.ui-tf__affix > svg { display: block; width: 16px; height: 16px; flex: none; }

/* Clear, reveal and copy: small buttons at the end */
.ui-tf__action {
  display: grid;
  place-items: center;
  flex: none;
  width: calc(var(--h) - 10px);
  height: calc(var(--h) - 10px);
  position: relative;
  max-width: 28px;
  max-height: 28px;
  margin: 0;
  padding: 0;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--ui-tf-muted);
  cursor: pointer;
  -webkit-tap-highlight-color: transparent;
  transition: background-color 140ms ease, color 140ms ease;
}
.ui-tf__action + .ui-tf__action { margin-left: -4px; }
/* Touch screens: bigger buttons and a hit area that reaches past them */
@media (pointer: coarse) {
  .ui-tf__action { width: 32px; height: 32px; max-width: none; max-height: none; }
  .ui-tf__action::before { content: ""; position: absolute; inset: -4px; }
}
.ui-tf__action:hover:not(:disabled) { background: var(--ui-tf-wash); color: var(--ui-tf-ink); }
.ui-tf__action:focus-visible { outline: 2px solid var(--ui-tf-focus); outline-offset: -2px; }
.ui-tf__action:disabled { opacity: 0.4; cursor: default; }
.ui-tf__action[data-copied] { color: var(--ui-tf-success); }
.ui-tf__action svg { display: block; }
.ui-tf__swap { display: grid; animation: ui-tf-swap 280ms var(--ui-tf-ease); }
.ui-tf__check { stroke-dasharray: 1; animation: ui-tf-draw 320ms 60ms var(--ui-tf-ease) both; }

/* Under the field: the hint, or the error in its place, and the count */
.ui-tf__foot { display: flex; align-items: flex-start; gap: 12px; min-width: 0; padding: 0 2px; }
.ui-tf__message {
  flex: 1;
  min-width: 0;
  margin: 0;
  font-size: 12.5px;
  line-height: 17px;
  color: var(--ui-tf-muted);
  overflow-wrap: anywhere;
  animation: ui-tf-message 260ms var(--ui-tf-ease);
}
.ui-tf[data-invalid] .ui-tf__message { color: var(--ui-tf-danger); }
.ui-tf__count { flex: none; margin-left: auto; font-size: 12px; line-height: 17px; font-variant-numeric: tabular-nums; color: var(--ui-tf-faint); transition: color 140ms ease; }
.ui-tf__count[data-over] { color: var(--ui-tf-danger); }
.ui-tf__sr { position: absolute; width: 1px; height: 1px; margin: -1px; padding: 0; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; border: 0; }
.ui-tf__count[data-full] { color: var(--ui-tf-text); }

@keyframes ui-tf-nudge {
  30% { transform: translateX(-3px); }
  65% { transform: translateX(2px); }
}
@keyframes ui-tf-message {
  from { opacity: 0; transform: translateY(-3px); filter: blur(2px); }
}
@keyframes ui-tf-reveal {
  from { filter: blur(4px); opacity: 0.4; }
}
@keyframes ui-tf-reveal-hide {
  from { filter: blur(3px); opacity: 0.5; }
}
@keyframes ui-tf-swap {
  from { opacity: 0; transform: scale(0.6); filter: blur(2px); }
}
@keyframes ui-tf-draw {
  from { stroke-dashoffset: 1; }
  to { stroke-dashoffset: 0; }
}

@media (prefers-reduced-motion: reduce) {
  .ui-tf *, .ui-tf[data-invalid] .ui-tf__box { animation-duration: 1ms !important; }
  .ui-tf__box { transition-duration: 1ms; }
}

/* Dark mode: follows a .dark class or data-theme="dark" on any ancestor, e.g. <html> */
:where(.dark, [data-theme="dark"]) .ui-tf {
  --ui-tf-ink: var(--aui-ink, #ededed);
  --ui-tf-text: #c8c8cc;
  --ui-tf-muted: var(--aui-muted, #8b8b92);
  --ui-tf-faint: var(--aui-placeholder, #5c5c63);
  --ui-tf-surface: var(--aui-surface, #19191b);
  --ui-tf-line: var(--aui-border, #2a2a2e);
  --ui-tf-edge: var(--aui-border-strong, #3a3a40);
  --ui-tf-edge-focus: var(--aui-border-strong, #4e4e55);
  --ui-tf-wash: #26262a;
  --ui-tf-readonly: #151517;
  --ui-tf-danger: var(--aui-danger, #ff8a7a);
  --ui-tf-danger-edge: color-mix(in srgb, var(--aui-red, #ff6b5f) 45%, transparent);
  --ui-tf-danger-edge-focus: rgba(255, 99, 105, 0.75);
  --ui-tf-danger-wash: color-mix(in srgb, var(--aui-red, #ff6b5f) 6%, transparent);
  --ui-tf-success: var(--aui-success, #7dcf9f);
  --ui-tf-focus: var(--aui-focus, rgba(77, 141, 255, 0.8));
}
`;function We(e){let t=e.trim();if(!t)return null;try{let e=new URL(/^https?:\/\//i.test(t)?t:`https://${t}`);return!/^https?:$/.test(e.protocol)||e.username||e.password?null:e.hostname.includes(`.`)||e.hostname===`localhost`||e.hostname.startsWith(`[`)?e.origin:null}catch{return null}}function Ge({title:e,onBack:t,children:n}){return(0,G.jsxs)(`section`,{className:`xp-sub`,"aria-label":e,children:[(0,G.jsxs)(`div`,{className:`xp-sub-h`,children:[(0,G.jsx)(f,{icon:L,label:a(`返回§插件面板里回到上一块`),size:`sm`,onClick:t}),(0,G.jsx)(`b`,{children:e})]}),n]})}function Ke({onAdd:e}){return(0,G.jsxs)(`button`,{type:`button`,className:`xp-entry`,onClick:e,children:[(0,G.jsxs)(`span`,{children:[(0,G.jsx)(`b`,{children:a(`连接我的 Captae 服务器`)}),(0,G.jsx)(`small`,{children:a(`自己部署了 Captae 的话，网页上的视频可以直接发到那里下`)})]}),(0,G.jsx)(C,{icon:j,size:14})]})}function qe({initial:e=``,error:t,busy:n,onBack:r,onConnect:i}){let[o,s]=(0,W.useState)(e),c=We(o);return(0,G.jsx)(Ge,{title:a(`我的 Captae 服务器`),onBack:r,children:(0,G.jsxs)(`div`,{className:`xp-form`,children:[(0,G.jsx)(Re,{label:a(`服务器地址`),placeholder:`https://captae.example.com`,value:o,inputClassName:`mono`,spellCheck:!1,autoComplete:`off`,autoFocus:!0,error:t??(o.trim()&&!c?a(`这不像一个网址§插件面板里填服务器地址`):void 0),onChange:e=>s(e.target.value),onKeyDown:e=>e.key===`Enter`&&c&&i(c)}),(0,G.jsx)(`p`,{className:`xp-p`,children:a(`点「连接」以后这里会显示一个配对码，再打开服务器的页面：登录一次，核对配对码，点「允许」。`)}),c?.startsWith(`http:`)&&(0,G.jsx)(`p`,{className:`xp-p`,children:a(`这个地址没有加密（http）：只在自己家的网络里这样连。`)}),(0,G.jsx)(P,{className:`cp-pill`,disabled:!c,loading:n,onClick:()=>c&&i(c),children:a(n?`正在找这台服务器…`:`连接§连接我的 Captae 服务器的按钮`)})]})})}function Je({srv:e,busy:t,onOpen:n,onCancel:r}){return(0,G.jsx)(Ge,{title:a(`我的 Captae 服务器`),onBack:r,children:(0,G.jsxs)(`div`,{className:`xp-form`,children:[(0,G.jsx)(`h2`,{className:`xp-ask`,children:e.opened?a(`在服务器的页面上点「允许」`):a(`记下这个配对码，再打开服务器的页面`)}),(0,G.jsxs)(`div`,{className:`xp-pair`,role:`group`,"aria-label":a(`配对码`),children:[(0,G.jsx)(`span`,{children:a(`配对码`)}),(0,G.jsx)(`code`,{className:`mono num`,children:e.code})]}),(0,G.jsx)(`p`,{className:`xp-p`,children:a(`服务器（{host}）的页面上会显示同一个配对码。两边一样才点「允许」。`,{host:e.host})}),(0,G.jsxs)(`div`,{className:`xp-acts`,children:[(0,G.jsx)(P,{variant:`secondary`,className:`cp-pill`,onClick:r,children:a(`取消`)}),(0,G.jsx)(P,{className:`cp-pill`,loading:t,onClick:n,children:e.opened?a(`再打开一次`):a(`打开服务器的页面`)})]}),e.opened&&(0,G.jsx)(`p`,{className:`xp-p`,children:a(`点了「允许」以后这里会自己连上，最多等 10 分钟。`)})]})})}function Ye({srv:e,dest:t,local:n,onDest:r,onRetry:i,onOpen:o,onReconnect:s,onForget:c}){let l=e.st===`ok`,u=e.st===`revoked`;return(0,G.jsxs)(`section`,{className:`xp-srv`,"aria-label":a(`我的 Captae 服务器`),children:[(0,G.jsxs)(`div`,{className:`xp-srv-h`,children:[(0,G.jsx)(`span`,{className:`cp-live`,"data-off":!l||void 0,"data-tone":l?void 0:`warn`}),(0,G.jsxs)(`span`,{className:`who`,children:[(0,G.jsx)(`b`,{className:`mono`,title:e.url,children:e.host}),(0,G.jsx)(`small`,{children:l?[a(`我的服务器`),e.free?a(`还剩{size}`,{size:e.free}):``].filter(Boolean).join(` · `):a(u?`服务器上撤销了这个浏览器的连接。要接着用，重新连接一次`:`连不上。服务器可能关着，或者这台电脑断网了`)})]}),(0,G.jsxs)(`span`,{className:`acts`,children:[l?(0,G.jsxs)(`button`,{type:`button`,className:`xp-link`,onClick:o,children:[a(`打开`),(0,G.jsx)(C,{icon:j,size:13})]}):u?(0,G.jsx)(P,{size:`sm`,variant:`secondary`,onClick:s,children:a(`重新连接`)}):(0,G.jsx)(P,{size:`sm`,variant:`secondary`,icon:(0,G.jsx)(C,{icon:N,size:14}),onClick:i,children:a(`再试一次`)}),(0,G.jsx)(ue,{align:`end`,"aria-label":a(`这台服务器的更多操作`),items:[{label:a(`断开这台服务器`),description:a(`这个浏览器不再把下载交给它`),icon:ce,danger:!0,onSelect:c}],trigger:({triggerProps:e})=>(0,G.jsx)(f,{icon:ae,label:a(`更多`),size:`sm`,...e})})]})]}),n?(0,G.jsxs)(`div`,{className:`xp-dest`,children:[(0,G.jsx)(`span`,{id:`xp-dest-l`,children:a(`下载到`)}),(0,G.jsx)(xe,{"aria-labelledby":`xp-dest-l`,size:`sm`,value:l?t:`local`,onChange:r,options:[{value:`local`,label:a(`这台电脑`)},{value:`server`,label:a(`我的服务器`),disabled:!l}]})]}):l?(0,G.jsx)(`p`,{className:`xp-dest-only`,children:a(`这台电脑上没有 Captae，下载都交给服务器`)}):(0,G.jsx)(`p`,{className:`xp-dest-only`,children:a(u?`这台电脑上没有 Captae，重新连上 {host} 以前下载不了`:`这台电脑上没有 Captae，{host} 连上以前下载不了`,{host:e.host})})]})}function Xe({given:e,onAsk:t}){return(0,G.jsxs)(`div`,{className:`cp-set-row xp-ck`,children:[(0,G.jsxs)(`div`,{children:[(0,G.jsx)(`b`,{children:a(`把这个网站的登录状态交给服务器`)}),(0,G.jsx)(`small`,{children:e?a(`{day}交过，再交一次会换成新的`,{day:w(e)}):a(`服务器下载要登录才能看的视频时用`)})]}),(0,G.jsx)(P,{size:`sm`,variant:`secondary`,onClick:t,children:a(e?`再交一次`:`交上去…`)})]})}function Ze({site:e,count:t,host:n,busy:r,onBack:i,onSend:o}){return(0,G.jsx)(Ge,{title:a(`交登录状态`),onBack:i,children:(0,G.jsxs)(`div`,{className:`xp-form`,children:[(0,G.jsx)(`h2`,{className:`xp-ask`,children:a(`把 {site} 的登录状态交给你的服务器？`,{site:e})}),(0,G.jsxs)(`ul`,{className:`xp-points`,children:[(0,G.jsxs)(`li`,{children:[(0,G.jsx)(`b`,{children:a(`交的是什么`)}),a(`这个网站存在浏览器里的登录信息（cookies），一共{n}条。别的网站的不交`,{n:t})]}),(0,G.jsxs)(`li`,{children:[(0,G.jsx)(`b`,{children:a(`交给谁`)}),a(`只发给 {host}，不经过别的地方`,{host:n})]}),(0,G.jsxs)(`li`,{children:[(0,G.jsx)(`b`,{children:a(`拿去做什么`)}),a(`服务器下载这个网站要登录才能看的视频时带上。在服务器的「设置 › 已登录的网站」里随时能删`)]})]}),(0,G.jsxs)(`div`,{className:`xp-acts`,children:[(0,G.jsx)(P,{variant:`secondary`,className:`cp-pill`,onClick:i,children:a(`取消`)}),(0,G.jsx)(P,{className:`cp-pill`,loading:r,onClick:o,children:a(`交给服务器`)})]})]})})}var Qe=[],$e=/HOST_MISSING|HOST_BROKEN|APP_NOT_RUNNING|HOST_GONE|TIMEOUT/,et=/SRV_OFFLINE|SRV_REVOKED/;function tt(e){let t=[`${e}/*`];try{let n=new URL(e);n.protocol===`http:`&&!n.hostname.startsWith(`[`)&&t.push(`https://${n.hostname}/*`)}catch{}return t}async function nt(e){if(!m||typeof chrome>`u`||!chrome.permissions)return!0;let t={origins:tt(e)};try{return await chrome.permissions.contains(t)?!0:await chrome.permissions.request(t)}catch{return!0}}var $=(()=>{let e=m?null:new URLSearchParams(location.search).get(`os`);return e===`mac`||e===`win`||e===`linux`?e:/Mac/.test(navigator.platform)?`mac`:/Win/.test(navigator.platform)?`win`:`linux`})(),rt=t($===`mac`?`没能打开 Captae。在「应用程序」里打开它，再点一次。`:$===`win`?`没能打开 Captae。从开始菜单打开它，再点一次。`:`没能打开 Captae。从应用列表里打开它，再点一次。`),it=t($===`mac`?`打开 Captae（在「应用程序」里）。`:$===`win`?`打开 Captae（在开始菜单里）。`:`打开 Captae（在应用列表里）。`),at=`https://github.com/sol1560/Captae/releases/latest`,ot=t($===`mac`?`打开 Captae 的安装包，把 Captae 拖进「Applications」。`:$===`win`?`运行 Captae 的安装程序。`:`安装 Captae（.deb 包或 AppImage）。`);function st(){let[e,t]=(0,W.useState)(null),[n,r]=(0,W.useState)(``),[i,o]=(0,W.useState)({}),[s,l]=(0,W.useState)({}),[u,f]=(0,W.useState)({}),[g,_]=(0,W.useState)({}),[v,y]=(0,W.useState)({}),[b,x]=(0,W.useState)(`all`),[S,w]=(0,W.useState)(``),[T,E]=(0,W.useState)(!1),D=m?null:new URLSearchParams(location.search),[O,A]=(0,W.useState)(D?.get(`view`)||`main`),[M,N]=(0,W.useState)(!1),[I,L]=(0,W.useState)(()=>D?.has(`adderr`)?a(`这个地址上没有找到 Captae 服务器。检查一下地址，或者在浏览器里先打开它看看`):``),[R,re]=(0,W.useState)(``),[z,B]=(0,W.useState)(null),ae=(0,W.useRef)(0),V=(0,W.useCallback)(async()=>{let e=++ae.current,n=await c({t:`state`});t(n),o(n.dl||{}),_(n.qual||{}),n.srvWait&&c({t:`server-state`}).then(n=>{e===ae.current&&t(e=>e&&{...e,...n,cookies:n.cookies,note:e.note})}).catch(()=>void 0);let r=n.note;return r&&B(r.kind===`connected`?{text:a(`服务器连上了，可以把下载交给它`)}:r.kind===`denied`?{text:a(`你在 {host} 的页面上点了「不允许」，没有连接`,{host:r.host}),warn:!0}:{text:a(`等了 10 分钟没有等到「允许」，这一次连接作废了`,{host:r.host}),warn:!0}),n},[]),oe=e?.server?.st===`pending`&&e.server.opened;(0,W.useEffect)(()=>{if(!oe)return;let e=setInterval(()=>void V().catch(()=>void 0),2e3);return()=>clearInterval(e)},[oe,V]),(0,W.useEffect)(()=>{V().catch(e=>r(e.message))},[V]);let se=e?.conn??null,H=e?.small??Qe,ce=!!e?.settings.small,U=(0,W.useMemo)(()=>[...e?.items??[],...ce?H:[]],[e,H,ce]),ue=e?.dest===`server`&&e.server?.st===`ok`,de=se===`ok`||ue,fe=(0,W.useRef)(new Set);(0,W.useEffect)(()=>{if(de)for(let e of U)fe.current.has(e.id)||(fe.current.add(e.id),e.small||(c({t:`check`,itemId:e.id}).then(t=>t.found&&f(n=>({...n,[e.id]:t}))).catch(()=>void 0),e.src===`page`&&!e.probe&&c({t:`probe`,itemId:e.id}).then(n=>t(t=>t&&{...t,items:t.items.map(t=>t.id===e.id?{...t,probe:n,name:n.title||t.name,img:t.img||n.thumbnail||void 0}:t)})).catch(()=>void 0)))},[de,U]);let K=(0,W.useMemo)(()=>Object.values(i).map(e=>e.job).filter(e=>typeof e==`number`&&e>0),[i]),q=K.join(`,`),pe=e?.server?.st===`ok`;(0,W.useEffect)(()=>{if(!(se===`ok`||pe)||!K.length)return;let e=!0,t=async()=>{let t=K;try{let n=await c({t:`jobs`,ids:t});if(!e)return;l(e=>{let t={...e};for(let e of n)t[e.id]=e;return t});let r=new Set(n.map(e=>e.id));o(e=>{let n=Object.entries(e).filter(([,e])=>e.job>0&&t.includes(e.job)&&!r.has(e.job));if(!n.length)return e;let i={...e};for(let[e]of n)delete i[e];return i})}catch{}};t();let n=setInterval(t,800);return()=>{e=!1,clearInterval(n)}},[se,pe,q]);let J=(0,W.useCallback)((e,t)=>{let n=t,r=n.code||n.message||``;et.test(r)?(V().catch(()=>void 0),e&&y(t=>({...t,[e.id]:n.message}))):$e.test(r)?(V().catch(()=>void 0),e&&/TIMEOUT|HOST_GONE/.test(r)&&y(t=>({...t,[e.id]:/TIMEOUT/.test(r)?a(`Captae 一直没回话，可能已经收下了：先看看 Captae 的下载列表`):a(`和 Captae 的连接断了一下，没交出去，再点一次下载`)}))):e&&y(t=>({...t,[e.id]:n.fail?.message||n.message||a(`没办成`)}))},[V]),me=(0,W.useCallback)(t=>{let n=Ae(t),r=Me(t,n,g,e?.settings.qpref);return r>=0?n[r].ch:{}},[g,e?.settings.qpref]),he=(0,W.useCallback)(async e=>{let t=me(e);y(t=>{let n={...t};return delete n[e.id],n}),o(n=>({...n,[e.id]:{job:0,ch:t}}));try{let n=await c({t:`download`,itemId:e.id,ch:t});o(r=>({...r,[e.id]:{job:n.id,ch:t}})),l(e=>({...e,[n.id]:n}))}catch(t){o(t=>{let n={...t};return delete n[e.id],n}),J(e,t)}},[me,J]),ge=(0,W.useCallback)(async e=>{let t=i[e.id];o(t=>{let n={...t};return delete n[e.id],n});try{await c({t:`stop`,itemId:e.id,job:t?.job||void 0})}catch(t){J(e,t)}},[i,J]),_e=(0,W.useCallback)(async e=>{let t=i[e.id];if(t?.job)try{await c({t:`save`,itemId:e.id,job:t.job}),l(e=>{let n=e[t.job];return n?.rec?{...e,[t.job]:{...n,phase:`merge`,rec:{...n.rec,stopping:!0,until:Date.now()}}}:e})}catch(t){let n=t;n.code!==`NOT_RECORDING`&&!/只有正在录制/.test(n.message||``)&&J(e,t)}},[i,J]),Y=(0,W.useCallback)(e=>{c({t:`open`,target:e}).then(()=>h()).catch(e=>J(null,e))},[J]),ve=(0,W.useCallback)((e,t)=>{_(n=>({...n,[e.id]:t.ch})),c({t:`qual`,itemId:e.id,ch:t.ch}).catch(()=>void 0)},[]),ye=(0,W.useCallback)(e=>{k({t:`share-item`,itemId:e.id,name:e.name,img:e.img,dur:e.dur}).catch(()=>c({t:`share`,itemId:e.id})).finally(()=>h())},[]),be=(0,W.useCallback)((e,n)=>{t(t=>t&&{...t,settings:{...t.settings,[e]:n}}),c({t:`settings`,patch:{[e]:n}}).catch(()=>void 0)},[t]),Se=(0,W.useCallback)(e=>{t(t=>t&&t.login?{...t,login:{...t.login,on:e}}:t),c({t:`login`,on:e}).catch(()=>void 0)},[]),Ce=(0,W.useCallback)(async e=>{let t=i[e.id];t?.job&&await c({t:`stop`,itemId:e.id,job:t.job}).catch(()=>void 0),he(e)},[i,he]),Te=(0,W.useCallback)(async()=>{w(`busy`),await c({t:`open`,target:{}}).catch(()=>void 0);for(let e=0;e<12;e++){if((await V().catch(()=>null))?.conn===`ok`){w(``),E(!0),setTimeout(()=>E(!1),3e3);return}await new Promise(e=>setTimeout(e,800))}w(`fail`)},[V]),Ee=(0,W.useCallback)(async e=>{N(!0),L(``),B(null);try{if(!await nt(e))throw Error(a(`浏览器没有让插件访问这个地址，连不了`));let t=await c({t:`server-begin`,url:e});if(t?.url&&t.url!==e&&!await nt(t.url))throw await c({t:`server-cancel`}).catch(()=>void 0),Error(a(`浏览器没有让插件访问这个地址，连不了`));await V(),A(`main`)}catch(e){L(e.message||a(`没办成`))}finally{N(!1)}},[V]),Oe=(0,W.useCallback)(()=>{N(!0),c({t:`server-open`}).then(()=>V()).catch(e=>L(e.message||a(`没办成`))).finally(()=>N(!1))},[V]),ke=(0,W.useCallback)(()=>{c({t:`server-cancel`}).catch(()=>void 0).then(()=>V().catch(()=>void 0))},[V]),je=(0,W.useCallback)(()=>{c({t:`server-forget`}).catch(()=>void 0).then(()=>V().catch(()=>void 0)).then(()=>B({text:a(`已经断开这台服务器。服务器的「浏览器插件」页里还留着这个浏览器，可以在那里撤销`)}))},[V]),Pe=(0,W.useCallback)(e=>{t(t=>t&&{...t,dest:e}),c({t:`dest`,dest:e}).catch(()=>void 0).then(()=>V().catch(()=>void 0))},[V]),Fe=(0,W.useCallback)(()=>{c({t:`server-retry`}).then(()=>V()).catch(()=>void 0)},[V]),Ie=(0,W.useCallback)(async()=>{N(!0);try{await c({t:`cookies-send`,site:e?.cookies?.site??``});let t=await V();A(`main`),B({text:a(`{site} 的登录状态已经交给服务器`,{site:t.cookies?.site??``})})}catch(e){A(`main`),B({text:e.message||a(`没办成`),warn:!0}),V().catch(()=>void 0)}finally{N(!1)}},[V,e?.cookies?.site]),Re=(0,W.useMemo)(()=>{let e={};for(let t of U)e[t.id]=Ne(t,i,s,u,ue);return e},[U,i,s,u,ue]);if(n)return(0,G.jsx)(ut,{conn:null,onGear:()=>void 0,children:(0,G.jsx)(p,{bare:!0,icon:null,title:a(`出了点问题`),text:n})});if(!e)return(0,G.jsx)(ut,{conn:null,onGear:()=>void 0,loading:!0});let X=e.server??{st:`none`},Z=e.conn===`ok`,ze=e.localUsable??Z,Be=X.st===`ok`,Q=Be&&e.dest===`server`?`server`:`local`,Ve=()=>`url`in X&&window.open(X.url,`_blank`,`noopener`),He=()=>{`url`in X&&(re(X.url),L(``),A(`add`))};if(X.st===`pending`)return(0,G.jsxs)(ut,{conn:e.conn,onGear:()=>Y({page:`extension`}),foot:null,children:[(0,G.jsx)(Je,{srv:X,busy:M,onOpen:Oe,onCancel:ke}),I&&(0,G.jsx)(`p`,{className:`xp-p xp-err`,children:I})]});if(O===`add`)return(0,G.jsx)(ut,{conn:e.conn,onGear:()=>Y({page:`extension`}),foot:null,children:(0,G.jsx)(qe,{initial:R||(D?.has(`adderr`)?`captae.example.co`:``),error:I||void 0,busy:M,onBack:()=>A(`main`),onConnect:Ee})});if(O===`cookies`&&Be&&e.cookies)return(0,G.jsx)(ut,{conn:e.conn,onGear:()=>Y({page:`extension`}),foot:null,children:(0,G.jsx)(Ze,{site:e.cookies.site,count:e.cookies.count,host:X.host,busy:M,onBack:()=>A(`main`),onSend:Ie})});let Ue=X.st!==`none`&&(0,G.jsx)(Ye,{srv:X,dest:Q,local:ze,onDest:Pe,onRetry:Fe,onOpen:Ve,onReconnect:He,onForget:je}),We=z&&(0,G.jsxs)(`div`,{className:z.warn?`xp-hello xp-stale`:`xp-hello`,role:`status`,children:[(0,G.jsx)(C,{icon:z.warn?F:te,size:15}),(0,G.jsx)(`span`,{children:z.text})]}),Ge=d(e.page.url||``),tt=Le(e.page.title)||Ge,$={all:U.length,video:0,audio:0,image:0};for(let e of U)$[e.kind]++;let rt=[`video`,`audio`,`image`].filter(e=>$[e]),it=U.filter(e=>b===`all`||e.kind===b),at=U.filter(e=>Re[e.id]?.k===`idle`),ot=U.filter(e=>Re[e.id]?.k===`run`).length,st=U.filter(e=>Re[e.id]?.k===`rec`||Re[e.id]?.k===`saving`).length;return(0,G.jsx)(ut,{conn:Q===`server`?`ok`:e.conn,label:Q===`server`&&!Z?a(`服务器已连上`):void 0,onGear:()=>Z?Y({page:`extension`}):Ve(),onOpen:()=>Y({}),foot:Q===`server`?(0,G.jsxs)(G.Fragment,{children:[(0,G.jsx)(`span`,{children:a(`下载的东西在你的服务器上`)}),(0,G.jsxs)(`button`,{type:`button`,className:`xp-link`,onClick:Ve,children:[a(`打开服务器`),(0,G.jsx)(C,{icon:j,size:13})]})]}):void 0,children:!Z&&Q!==`server`?(0,G.jsxs)(G.Fragment,{children:[We,/^https?:/.test(e.page.url||``)&&(0,G.jsx)(ct,{title:tt,sub:Ge,canClone:!1}),(0,G.jsx)(dt,{conn:e.conn,reason:e.reason,waking:S,onWake:Te,onRetry:()=>V().catch(()=>void 0)}),X.st===`none`?(0,G.jsx)(Ke,{onAdd:()=>A(`add`)}):Ue]}):(0,G.jsxs)(G.Fragment,{children:[We,T&&(0,G.jsxs)(`div`,{className:`xp-hello`,role:`status`,children:[(0,G.jsx)(C,{icon:te,size:15}),a(`Captae 已连上，现在可以下载了`)]}),e.stale&&(0,G.jsxs)(`div`,{className:`xp-hello xp-stale`,role:`status`,children:[(0,G.jsx)(C,{icon:F,size:15}),(0,G.jsx)(`span`,{children:a(`插件比 Captae {version} 旧，到扩展程序页面点「重新加载」`,{version:e.stale})}),(0,G.jsx)(`button`,{type:`button`,className:`xp-link`,onClick:lt,children:a(`打开`)})]}),(0,G.jsx)(ct,{title:tt,sub:Ge,found:U.length?a(`在这个页面找到{n}个`,{n:U.length}):void 0,canClone:Z}),U.length?(0,G.jsxs)(G.Fragment,{children:[rt.length>1&&(0,G.jsx)(`div`,{className:`xp-seg`,children:(0,G.jsx)(xe,{"aria-label":a(`按类型看`),size:`sm`,fullWidth:!0,value:b,onChange:x,options:[{value:`all`,label:a(`全部`),count:$.all},...rt.map(e=>({value:e,label:a(De[e]),count:$[e]}))]})}),(0,G.jsx)(`ul`,{className:`xp-rows`,"aria-label":a(`这个页面能下载的`),children:it.map(t=>(0,G.jsx)(pt,{it:t,view:Re[t.id],err:v[t.id],loginOff:Q!==`server`&&e.login?.on===!1,canAI:Z,qual:g,qpref:e.settings.qpref,onDownload:he,onRetry:Ce,onStop:ge,onSave:_e,onPick:ve,onAI:ye,onOpen:Y},t.id))}),H.length>0&&(b===`all`||b===`image`)&&(0,G.jsx)(mt,{n:H.length,on:ce,onToggle:()=>be(`small`,!ce)}),(0,G.jsx)(`div`,{className:`xp-all`,children:(0,G.jsx)(P,{className:`cp-pill`,disabled:!at.length,icon:at.length?(0,G.jsx)(C,{icon:ne,size:15}):ot||st?(0,G.jsx)(ee,{size:14}):(0,G.jsx)(C,{icon:te,size:15}),onClick:async()=>{for(let e of at)await he(e)},children:at.length?a(`全部下载（{n}）`,{n:at.length}):ot?a(`正在下载{n}个…`,{n:ot}):a(st?`正在录直播…`:Q===`server`?`都在服务器上了`:`都在 Captae 里了`)})})]}):(0,G.jsxs)(G.Fragment,{children:[(0,G.jsx)(p,{className:`xp-empty`,bare:!0,icon:le,title:H.length?a(`这个页面只找到小图片`):a(`这个页面没找到能下载的视频或图片`),text:a(Z?`有的网站要先点播放，视频才会出现。手上有链接的话，也可以直接交给 Captae。`:`有的网站要先点播放，视频才会出现。手上有链接的话，也可以打开服务器的网页，粘贴进去下载。`),action:Z?(0,G.jsx)(P,{variant:`secondary`,size:`sm`,icon:(0,G.jsx)(C,{icon:ie,size:15}),onClick:()=>Y({paste:!0}),children:a(`粘贴链接下载`)}):void 0}),H.length>0&&(0,G.jsx)(mt,{n:H.length,on:ce,onToggle:()=>be(`small`,!ce)})]}),Ue,(0,G.jsxs)(`div`,{className:`xp-opts cp-group`,role:`group`,"aria-label":a(`插件设置`),children:[(0,G.jsx)(`div`,{className:`cp-set-sw`,children:(0,G.jsx)(we,{size:`sm`,placement:`end`,label:a(`在网页上显示下载按钮`),checked:e.settings.inj,onChange:e=>be(`inj`,e.target.checked)})}),Q===`server`&&e.cookies?.site&&(0,G.jsx)(Xe,{site:e.cookies.site,given:e.cookies.given,onAsk:()=>A(`cookies`)}),Q!==`server`&&e.login?.site&&(0,G.jsx)(`div`,{className:`cp-set-sw`,children:(0,G.jsx)(we,{size:`sm`,placement:`end`,label:a(`带上这个网站的登录状态`),description:a(`要登录才能看的视频也能下`),checked:e.login.on,onChange:e=>Se(e.target.checked)})})]}),X.st===`none`&&(0,G.jsx)(Ke,{onAdd:()=>A(`add`)})]})})}function ct({title:e,sub:t,found:n,canClone:r}){let i=e=>{k({t:e}).catch(()=>void 0),h()},[o,s]=(0,W.useState)(!1);return(0,W.useEffect)(()=>{c({t:`magpie`}).then(()=>s(!0),()=>void 0)},[]),(0,G.jsxs)(`section`,{className:`xp-page`,"aria-label":a(`这个网页`),children:[(0,G.jsxs)(`div`,{className:`xp-page-t`,children:[(0,G.jsx)(`strong`,{title:e,children:e}),(0,G.jsxs)(`span`,{children:[(0,G.jsx)(`span`,{className:`h`,children:t}),n&&(0,G.jsx)(`span`,{className:`n`,children:n})]})]}),(0,G.jsx)(ue,{align:`end`,"aria-label":a(`存下这个网页`),items:[{label:a(`存成网页`),description:a(`一个 .html，断网也能打开`),icon:z,onSelect:()=>i(`ctx-page`)},{label:a(`存成 Markdown`),description:a(`只要正文和图片`),icon:oe,onSelect:()=>i(`ctx-md`)},{label:a(`复刻整站…`),description:a(r?`录下每个请求，在这台电脑上回放`:`要 Captae 开着`),icon:re,divider:!0,disabled:!r,onSelect:()=>i(`ctx-clone`)},...o?[{label:a(`用 AI 复刻成可改的工程…`),description:a(r?`经 magpie 重写成 HTML / CSS`:`要 Captae 开着`),icon:A,disabled:!r,onSelect:()=>{c({t:`ai-open`}).catch(()=>void 0),h()}}]:[]],trigger:({triggerProps:e})=>(0,G.jsx)(P,{size:`sm`,variant:`secondary`,icon:(0,G.jsx)(C,{icon:R,size:14}),...e,children:a(`存下`)})})]})}function lt(){typeof chrome<`u`&&chrome.runtime?.id&&chrome.tabs.create({url:`chrome://extensions/?id=${chrome.runtime.id}`}).catch(()=>void 0)}function ut({conn:e,onGear:t,onOpen:n,loading:r,children:i,label:o,foot:s}){let c=o??(e===`ok`?a(`已连上`):e===`off`?a(`没有打开`):e===`nohost`?a(`没有安装`):e===`broken`?a(`连不上`):``);return(0,G.jsxs)(`div`,{className:`xp`,"data-conn":e??void 0,children:[(0,G.jsxs)(`header`,{className:`xp-head`,children:[(0,G.jsx)(T,{size:20}),(0,G.jsx)(`b`,{children:`Captae`}),(0,G.jsxs)(`span`,{className:`st`,children:[r?(0,G.jsx)(ee,{size:12,label:a(`正在连接 Captae`)}):e&&(0,G.jsx)(`span`,{className:`cp-live`,"data-off":e!==`ok`||void 0,"data-tone":e===`ok`?void 0:`warn`}),c,e===`ok`&&(0,G.jsx)(E,{content:a(`在 Captae 里打开「浏览器插件」页`),side:`bottom`,align:`end`,children:(0,G.jsx)(f,{icon:H,label:a(`插件设置`),title:``,size:`sm`,onClick:t})})]})]}),i,s===null?null:s?(0,G.jsx)(`footer`,{className:`xp-foot`,children:s}):(0,G.jsxs)(`footer`,{className:`xp-foot`,children:[(0,G.jsx)(`span`,{children:a(`下载的东西都在 Captae 里`)}),n&&e===`ok`&&(0,G.jsxs)(`button`,{type:`button`,className:`xp-link`,onClick:n,children:[a(`打开 Captae`),(0,G.jsx)(C,{icon:j,size:13})]})]})]})}function dt({conn:e,reason:t,waking:n,onWake:r,onRetry:i}){if(e===`off`)return(0,G.jsx)(p,{className:`xp-off`,bare:!0,icon:(0,G.jsx)(T,{size:36}),title:a(`Captae 没有打开`),text:a(n===`fail`?rt:`下载都由电脑上的 Captae 完成，打开它就能用。`),action:(0,G.jsx)(P,{size:`sm`,loading:n===`busy`,onClick:r,children:a(n===`busy`?`正在打开…`:n===`fail`?`再试一次`:`打开 Captae`)})});let o=e===`broken`;return(0,G.jsxs)(`div`,{className:`xp-off`,children:[(0,G.jsx)(p,{bare:!0,icon:(0,G.jsx)(T,{size:36}),title:a(o?`连不上 Captae`:`电脑上还没有 Captae`),text:a(o?t===`forbidden`?`Captae 没认出这个插件（插件的身份对不上）。`:`Captae 的连接程序没能启动，可能被移动或删掉了。`:`下载都由电脑上的 Captae 完成，装好就能用。`),action:(0,G.jsxs)(G.Fragment,{children:[!o&&(0,G.jsx)(P,{size:`sm`,variant:`secondary`,onClick:()=>window.open(at,`_blank`,`noopener`),children:a(`下载 Captae`)}),(0,G.jsx)(P,{size:`sm`,variant:`secondary`,icon:(0,G.jsx)(C,{icon:N,size:14}),onClick:i,children:a(`再检查一次`)})]})}),(0,G.jsx)(`ol`,{className:`xp-steps`,children:o?(0,G.jsxs)(G.Fragment,{children:[(0,G.jsx)(`li`,{children:a(it)}),(0,G.jsx)(`li`,{children:a(`到 Captae 的「浏览器插件」页，点「修复」。`)}),(0,G.jsx)(`li`,{children:a(`回到这里点「再检查一次」。`)})]}):(0,G.jsxs)(G.Fragment,{children:[(0,G.jsx)(`li`,{children:a(ot)}),(0,G.jsx)(`li`,{children:a(`打开一次 Captae，它会自己连上这个浏览器。`)}),(0,G.jsx)(`li`,{children:a(`已经装了还连不上：到 Captae 的「浏览器插件」页点「修复」。`)})]})})]})}function ft(e,t,n){let r=e?.message||t;return n&&(e?.code===`need_login`||e?.code===`need_verify`)?a(`{msg}（下面「带上这个网站的登录状态」关着）`,{msg:r}):r}function pt({it:e,view:t,err:n,loginOff:r,canAI:i=!0,qual:o,qpref:s,onDownload:c,onRetry:l,onStop:u,onSave:d,onPick:p,onAI:m,onOpen:h}){let g=Ae(e),y=Me(e,g,o,s),x=y>=0?g[y]:null,S=Fe(e),[w,T]=(0,W.useState)(!1),D=t.k===`rec`;(0,W.useEffect)(()=>{D||T(!1)},[D]);let O,k;switch(t.k){case`rec`:{let n=t.job.got>0?v(t.job.got):``;O=w?(0,G.jsx)(`span`,{className:`bad`,children:n?a(`取消这次录制？已经录的{size}会被删掉。想留下录到的部分，点「停止并保存」。`,{size:n}):a(`取消这次录制？已经录到的会被删掉。想留下录到的部分，点「停止并保存」。`)}):(0,G.jsxs)(`span`,{className:`num`,children:[(0,G.jsx)(`span`,{className:`cp-rec-dot`,"aria-hidden":!0}),_(`正在录制 · 已录 {time}`,{time:(0,G.jsx)(b,{from:t.job.rec.since,asClock:!0})}),n&&` · ${n}`]}),k=w?(0,G.jsxs)(G.Fragment,{children:[(0,G.jsx)(P,{variant:`ghost`,size:`sm`,onClick:()=>T(!1),autoFocus:!0,children:a(`继续录`)}),(0,G.jsx)(P,{variant:`secondary`,size:`sm`,onClick:()=>d(e),children:a(`停止并保存`)}),(0,G.jsx)(P,{variant:`destructive`,size:`sm`,onClick:()=>u(e),children:a(`取消录制`)})]}):(0,G.jsxs)(G.Fragment,{children:[(0,G.jsx)(P,{variant:`ghost`,size:`sm`,onClick:()=>T(!0),children:a(`取消录制`)}),(0,G.jsx)(P,{size:`sm`,icon:(0,G.jsx)(C,{icon:M,size:14}),onClick:()=>d(e),children:a(`停止并保存`)})]});break}case`saving`:O=(0,G.jsxs)(`span`,{className:`num`,children:[t.job.rec?.interrupted?a(`正在整理上次录到的部分`):a(`正在保存录到的部分`),t.job.got>0?` · ${v(t.job.got)}`:``]}),k=(0,G.jsx)(ee,{size:14,label:a(`正在保存录到的部分`)});break;case`run`:O=(0,G.jsx)(`span`,{className:`num`,children:`${a(De[e.kind])} · ${t.text}`}),k=(0,G.jsx)(E,{content:a(`停止下载`),side:`left`,children:(0,G.jsx)(`button`,{type:`button`,className:`xp-ring`,"aria-label":a(`{status}，点一下停止`,{status:t.text}),onClick:()=>u(e),children:(0,G.jsx)(_t,{p:t.p,busy:t.busy})})});break;case`done`:case`got`:O=(0,G.jsxs)(`span`,{children:[S.join(` · `),` · `,(0,G.jsx)(`span`,{className:`ok`,children:t.k===`done`&&t.job.rec?a(`录好了`):a(`下载过了`)})]}),k=(0,G.jsx)(f,{icon:te,label:t.k===`done`&&t.job.rec?a(`录好了，在 Captae 里打开`):a(`下载过了，在 Captae 里打开`),size:`sm`,className:`xp-got`,onClick:()=>h(t.k===`got`?{asset:t.check.assetId,srv:!!t.check.srv}:t.job.assetId==null?{page:`library`,srv:!!t.job.srv}:{asset:t.job.assetId,srv:!!t.job.srv})});break;case`failed`:O=(0,G.jsx)(`span`,{className:`bad`,children:ft(t.job.fail,t.job.err||a(`没下载成功`),r)}),k=(0,G.jsx)(f,{icon:N,label:a(`再试一次`),variant:`secondary`,size:`sm`,onClick:()=>l(e)});break;case`choose`:O=(0,G.jsx)(`span`,{children:(t.job.entries||[]).length?a(`{n}个视频，在 Captae 里选`,{n:t.job.entries.length}):a(`播放列表，在 Captae 里选`)}),k=(0,G.jsx)(f,{icon:se,label:a(`在 Captae 里选要下的`),variant:`secondary`,size:`sm`,onClick:()=>h({page:`downloads`,job:t.job.id})});break;default:{let t=x?.size||Ie(e),r=g.length>1&&!!x;O=(0,G.jsxs)(G.Fragment,{children:[(0,G.jsx)(`span`,{children:S.join(` · `)+(!r&&t?` · `+t:``)}),r?(0,G.jsx)(ue,{align:`start`,title:a(`清晰度`),width:200,items:g.map((t,n)=>({label:t.label,description:[t.size,t.rec?a(`推荐`):``].filter(Boolean).join(` · `)||void 0,checked:n===y,onSelect:()=>p(e,t)})),trigger:({triggerProps:t})=>(0,G.jsxs)(`button`,{type:`button`,className:`xp-q`,"aria-label":a(`{name} 的清晰度：{quality}`,{name:e.name,quality:x.label}),...t,children:[x.label,(0,G.jsx)(C,{icon:I,size:11})]})}):null,r&&t&&(0,G.jsx)(`span`,{className:`num`,children:t})]}),n&&(O=(0,G.jsx)(`span`,{className:`bad`,children:n})),k=(0,G.jsxs)(G.Fragment,{children:[e.kind===`video`&&i&&(0,G.jsx)(E,{content:a(`发给 AI`),side:`left`,children:(0,G.jsx)(f,{icon:A,label:a(`把「{name}」发给 AI`,{name:e.name}),title:``,size:`sm`,className:`xp-ai`,onClick:()=>m(e)})}),(0,G.jsx)(E,{content:a(`下载`),side:`left`,children:(0,G.jsx)(f,{icon:ne,label:a(`下载「{name}」`,{name:e.name}),title:``,variant:`secondary`,size:`sm`,onClick:()=>c(e)})})]})}}return(0,G.jsxs)(`li`,{className:`xp-row`,"data-v":t.k,"data-ask":w||void 0,children:[(0,G.jsx)(gt,{it:e}),(0,G.jsxs)(`div`,{className:`body`,children:[(0,G.jsx)(`strong`,{title:e.name,children:e.name}),(0,G.jsx)(`div`,{className:`m`,children:O})]}),(0,G.jsx)(`div`,{className:`act`,children:k})]})}function mt({n:e,on:t,onToggle:n}){return(0,G.jsxs)(`div`,{className:`xp-small`,children:[(0,G.jsx)(`span`,{children:a(t?`列出了{n}张小图片`:`还有{n}张小图片没列出来`,{n:e})}),(0,G.jsx)(`button`,{type:`button`,className:`xp-link`,"aria-pressed":t,onClick:n,children:a(t?`收起`:`显示`)})]})}var ht={video:le,audio:V,image:B};function gt({it:e}){let t=e.kind===`image`?e.url:e.img||e.probe?.thumbnail||``,n=(0,W.useRef)(null),[r,i]=(0,W.useState)(``),[a,o]=(0,W.useState)(!1);return(0,W.useLayoutEffect)(()=>{o(!1),i(n.current?.complete&&n.current.naturalWidth?`now`:``)},[t]),(0,G.jsxs)(`span`,{className:`xp-th`,"data-kind":e.kind,children:[(0,G.jsx)(C,{icon:ht[e.kind],size:16}),t&&!a&&(0,G.jsx)(`img`,{ref:n,src:t,alt:``,loading:`lazy`,referrerPolicy:`no-referrer`,"data-ok":r||void 0,onLoad:t=>{i(e=>e||`fade`);let n=t.currentTarget;e.kind===`image`&&!e.dims&&n.naturalWidth&&c({t:`dims`,itemId:e.id,dims:[n.naturalWidth,n.naturalHeight]}).catch(()=>void 0)},onError:()=>o(!0)})]})}function _t({p:e,busy:t}){return(0,G.jsxs)(`svg`,{width:`18`,height:`18`,viewBox:`0 0 16 16`,"aria-hidden":!0,className:`xp-ringsvg`,children:[(0,G.jsx)(`circle`,{cx:`8`,cy:`8`,r:`6`,fill:`none`,stroke:`var(--ring-track)`,strokeWidth:`2`}),t?(0,G.jsx)(`circle`,{className:`cp-pulse`,cx:`8`,cy:`8`,r:`2.5`,fill:`var(--ink-3)`}):(0,G.jsx)(`circle`,{cx:`8`,cy:`8`,r:`6`,fill:`none`,stroke:`var(--accent)`,strokeWidth:`2`,pathLength:100,strokeDasharray:`${Math.max(0,Math.min(1,e))*100} 100`,strokeLinecap:`round`,transform:`rotate(-90 8 8)`}),(0,G.jsx)(`rect`,{className:`sq`,x:`5.6`,y:`5.6`,width:`4.8`,height:`4.8`,rx:`1`,fill:`var(--ink)`})]})}n(Object.assign({"../i18n/locales/de/common.json":()=>u(()=>import(`./i18n/de-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/de/popup.json":()=>u(()=>import(`./i18n/de-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/en/common.json":()=>u(()=>import(`./i18n/en-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/en/popup.json":()=>u(()=>import(`./i18n/en-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/es/common.json":()=>u(()=>import(`./i18n/es-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/es/popup.json":()=>u(()=>import(`./i18n/es-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/fr/common.json":()=>u(()=>import(`./i18n/fr-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/fr/popup.json":()=>u(()=>import(`./i18n/fr-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ja/common.json":()=>u(()=>import(`./i18n/ja-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ja/popup.json":()=>u(()=>import(`./i18n/ja-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ko/common.json":()=>u(()=>import(`./i18n/ko-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ko/popup.json":()=>u(()=>import(`./i18n/ko-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/zh-TW/common.json":()=>u(()=>import(`./i18n/zh-TW-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/zh-TW/popup.json":()=>u(()=>import(`./i18n/zh-TW-popup.js`).then(e=>e.default),[],import.meta.url)}));async function vt(){let e=m?await c({t:`lang`}).catch(()=>null):new URLSearchParams(location.search).get(`lang`)||`zh-CN`;await s(r(e)??r(navigator.language)??`en`)}O(m?`system`:o()),D().then(vt).catch(e=>console.error(e)).finally(()=>(0,U.createRoot)(document.getElementById(`root`)).render((0,G.jsx)(W.StrictMode,{children:(0,G.jsx)(st,{})})));