import{A as e,C as t,D as n,M as r,N as i,O as a,P as o,S as s,T as c,_ as l,a as u,b as d,c as f,d as p,f as m,g as h,h as g,j as _,k as v,l as y,m as b,n as x,o as S,p as C,r as w,s as T,t as E,u as D,v as O,w as k,x as A,y as j}from"./parts.js";import{a as M,i as N,n as P,r as F,t as I}from"./button.js";import{t as L}from"./spinner.js";var ee=[[`circle`,{cx:`12`,cy:`12`,r:`10`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M12 8V12`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M12.125 15.75H12M12.25 15.75C12.25 15.8881 12.1381 16 12 16C11.8619 16 11.75 15.8881 11.75 15.75C11.75 15.6119 11.8619 15.5 12 15.5C12.1381 15.5 12.25 15.6119 12.25 15.75Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}]],te=[[`path`,{d:`M18 9.00005C18 9.00005 13.5811 15 12 15C10.4188 15 6 9 6 9`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],ne=[[`path`,{d:`M15 6C15 6 9.00001 10.4189 9 12C8.99999 13.5812 15 18 15 18`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],R=[[`path`,{d:`M22 12C22 6.47715 17.5228 2 12 2C6.47715 2 2 6.47715 2 12C2 17.5228 6.47715 22 12 22C17.5228 22 22 17.5228 22 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M8 12.5L10.5 15L16 9`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],re=[[`path`,{d:`M16.9504 12.1817C17.1981 12.814 16.5076 13.5726 15.1267 15.0899C13.6702 16.6902 12.9201 17.4904 12 17.5C11.0799 17.4904 10.3298 16.6902 8.87331 15.0899C7.49239 13.5726 6.80193 12.814 7.04964 12.1817C7.05868 12.1586 7.06851 12.1359 7.0791 12.1135C7.34928 11.542 8.24477 11.5029 10 11.5002V4.99998C10 4.53501 10 4.30253 10.0511 4.11179C10.1898 3.59414 10.5941 3.1898 11.1118 3.05111C11.3025 3 11.535 3 12 3C12.4649 3 12.6974 3 12.8882 3.05111C13.4058 3.1898 13.8102 3.59414 13.9489 4.11179C14 4.30253 14 4.53501 14 4.99998V11.5002C15.7552 11.5029 16.6507 11.542 16.9209 12.1135C16.9315 12.1359 16.9413 12.1586 16.9504 12.1817Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M5.00006 21H19.0001`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],z=[[`path`,{d:`M4 7C4.58984 7.60684 6.15973 10 7 10C7.84027 10 9.41016 7.60684 10 7M7 9L7 2`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M4 13L4 14.5442C4 17.7892 4 19.4117 4.88607 20.5107C5.06508 20.7327 5.26731 20.9349 5.48933 21.1139C6.58831 22 8.21082 22 11.4558 22C12.1614 22 12.5141 22 12.8372 21.886C12.9044 21.8623 12.9702 21.835 13.0345 21.8043C13.3436 21.6564 13.593 21.407 14.0919 20.9081L18.8284 16.1716C19.4065 15.5935 19.6955 15.3045 19.8478 14.9369C20 14.5694 20 14.1606 20 13.3431V10C20 6.22876 20 4.34315 18.8284 3.17157C17.6569 2 15.7712 2 12 2M13 21.5V21C13 18.1716 13 16.7574 13.8787 15.8787C14.7574 15 16.1716 15 19 15H19.5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],B=[[`circle`,{cx:`12`,cy:`12`,r:`10`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M8 12C8 18 12 22 12 22C12 22 16 18 16 12C16 6 12 2 12 2C12 2 8 6 8 12Z`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M21 15H3`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M21 9H3`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`3`}]],ie=[[`path`,{d:`M16.7685 3H8.23147C6.06757 3 4.98562 3 4.39152 3.70888C3.79742 4.41777 3.9697 5.50319 4.31426 7.67402L5.68897 16.3351C5.98587 18.2056 6.416 18.7661 8.18181 19.4563L11.0756 20.5873C11.7796 20.8624 12.1316 21 12.5 21C12.8684 21 13.2204 20.8624 13.9244 20.5873L16.8182 19.4563C18.584 18.7661 19.0141 18.2056 19.311 16.3351L20.6857 7.67402C21.0303 5.50319 21.2026 4.41777 20.6085 3.70888C20.0144 3 18.9324 3 16.7685 3Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M15.5 8H10.5269C9.61889 8 9.43592 8.18899 9.51742 9.09276L9.69841 11.0998C9.76714 11.862 9.94159 12.0141 10.7079 12.0141H13.8631C14.788 12.0141 14.9719 12.2076 14.8706 13.1264L14.7013 14.6624C14.6333 15.2803 14.6139 15.3041 14.0195 15.5038L12.7852 15.9187C12.4624 16.0271 12.4565 16.0271 12.1337 15.9187L10.7602 15.4571C10.3907 15.3329 10.2668 15.1818 10.2007 14.8117`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}]],V=[[`circle`,{cx:`7.5`,cy:`7.5`,r:`1.5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M2.5 12C2.5 7.52166 2.5 5.28249 3.89124 3.89124C5.28249 2.5 7.52166 2.5 12 2.5C16.4783 2.5 18.7175 2.5 20.1088 3.89124C21.5 5.28249 21.5 7.52166 21.5 12C21.5 16.4783 21.5 18.7175 20.1088 20.1088C18.7175 21.5 16.4783 21.5 12 21.5C7.52166 21.5 5.28249 21.5 3.89124 20.1088C2.5 18.7175 2.5 16.4783 2.5 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M5 21C9.37246 15.775 14.2741 8.88406 21.4975 13.5424`,stroke:`currentColor`,strokeWidth:`1.5`,key:`2`}]],ae=[[`path`,{d:`M9.14339 10.691L9.35031 10.4841C11.329 8.50532 14.5372 8.50532 16.5159 10.4841C18.4947 12.4628 18.4947 15.671 16.5159 17.6497L13.6497 20.5159C11.671 22.4947 8.46279 22.4947 6.48405 20.5159C4.50532 18.5372 4.50532 15.329 6.48405 13.3503L6.9484 12.886`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M17.0516 11.114L17.5159 10.6497C19.4947 8.67095 19.4947 5.46279 17.5159 3.48405C15.5372 1.50532 12.329 1.50532 10.3503 3.48405L7.48405 6.35031C5.50532 8.32904 5.50532 11.5372 7.48405 13.5159C9.46279 15.4947 12.671 15.4947 14.6497 13.5159L14.8566 13.309`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}]],oe=[[`path`,{d:`M6.00449 12.5V12M18.0045 12.5V12M12.0045 12.5V12M7.00449 12.5C7.00449 11.9477 6.55677 11.5 6.00449 11.5C5.4522 11.5 5.00449 11.9477 5.00449 12.5C5.00449 13.0523 5.4522 13.5 6.00449 13.5C6.55677 13.5 7.00449 13.0523 7.00449 12.5ZM19.0045 12.5C19.0045 11.9477 18.5568 11.5 18.0045 11.5C17.4522 11.5 17.0045 11.9477 17.0045 12.5C17.0045 13.0523 17.4522 13.5 18.0045 13.5C18.5568 13.5 19.0045 13.0523 19.0045 12.5ZM13.0045 12.5C13.0045 11.9477 12.5568 11.5 12.0045 11.5C11.4522 11.5 11.0045 11.9477 11.0045 12.5C11.0045 13.0523 11.4522 13.5 12.0045 13.5C12.5568 13.5 13.0045 13.0523 13.0045 12.5Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}]],se=[[`path`,{d:`M7 9.5C7 10.8807 5.88071 12 4.5 12C3.11929 12 2 10.8807 2 9.5C2 8.11929 3.11929 7 4.5 7C5.88071 7 7 8.11929 7 9.5ZM7 9.5V2C7.33333 2.5 7.6 4.6 10 5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`circle`,{cx:`10.5`,cy:`19.5`,r:`2.5`,stroke:`currentColor`,strokeWidth:`1.5`,key:`1`}],[`circle`,{cx:`20`,cy:`18`,r:`2`,stroke:`currentColor`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M13 19.5L13 11C13 10.09 13 9.63502 13.2466 9.35248C13.4932 9.06993 13.9938 9.00163 14.9949 8.86504C18.0085 8.45385 20.2013 7.19797 21.3696 6.42937C21.6498 6.24509 21.7898 6.15295 21.8949 6.20961C22 6.26627 22 6.43179 22 6.76283V17.9259`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`3`}],[`path`,{d:`M13 13C17.8 13 21 10.6667 22 10`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`4`}]],H=[[`path`,{d:`M16.5 2V5M7.5 2V5M12 2V5`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M13 3.5H11C7.70017 3.5 6.05025 3.5 5.02513 4.52513C4 5.55025 4 7.20017 4 10.5V15C4 18.2998 4 19.9497 5.02513 20.9749C6.05025 22 7.70017 22 11 22H13C16.2998 22 17.9497 22 18.9749 20.9749C20 19.9497 20 18.2998 20 15V10.5C20 7.20017 20 5.55025 18.9749 4.52512C17.9497 3.5 16.2998 3.5 13 3.5Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M8 15H12M8 11H16`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}]],U=[[`path`,{d:`M2.50012 7.5H21.5001`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M17.0001 2.5L14.0001 7.5`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M10.0001 2.5L7.00012 7.5`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M2.5 12C2.5 7.52166 2.5 5.28249 3.89124 3.89124C5.28249 2.5 7.52166 2.5 12 2.5C16.4783 2.5 18.7175 2.5 20.1088 3.89124C21.5 5.28249 21.5 7.52166 21.5 12C21.5 16.4783 21.5 18.7175 20.1088 20.1088C18.7175 21.5 16.4783 21.5 12 21.5C7.52166 21.5 5.28249 21.5 3.89124 20.1088C2.5 18.7175 2.5 16.4783 2.5 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`3`}],[`path`,{d:`M14.9531 14.8948C14.8016 15.5215 14.0857 15.9644 12.6539 16.8502C11.2697 17.7064 10.5777 18.1346 10.0199 17.9625C9.78934 17.8913 9.57925 17.7562 9.40982 17.57C9 17.1198 9 16.2465 9 14.5C9 12.7535 9 11.8802 9.40982 11.4299C9.57925 11.2438 9.78934 11.1087 10.0199 11.0375C10.5777 10.8654 11.2697 11.2936 12.6539 12.1498C14.0857 13.0356 14.8016 13.4785 14.9531 14.1052C15.0156 14.3639 15.0156 14.6361 14.9531 14.8948Z`,stroke:`currentColor`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`4`}]],W=[[`path`,{d:`M15.5 12C15.5 13.933 13.933 15.5 12 15.5C10.067 15.5 8.5 13.933 8.5 12C8.5 10.067 10.067 8.5 12 8.5C13.933 8.5 15.5 10.067 15.5 12Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M21.011 14.0965C21.5329 13.9558 21.7939 13.8854 21.8969 13.7508C22 13.6163 22 13.3998 22 12.9669V11.0332C22 10.6003 22 10.3838 21.8969 10.2493C21.7938 10.1147 21.5329 10.0443 21.011 9.90358C19.0606 9.37759 17.8399 7.33851 18.3433 5.40087C18.4817 4.86799 18.5509 4.60156 18.4848 4.44529C18.4187 4.28902 18.2291 4.18134 17.8497 3.96596L16.125 2.98673C15.7528 2.77539 15.5667 2.66972 15.3997 2.69222C15.2326 2.71472 15.0442 2.90273 14.6672 3.27873C13.208 4.73448 10.7936 4.73442 9.33434 3.27864C8.95743 2.90263 8.76898 2.71463 8.60193 2.69212C8.43489 2.66962 8.24877 2.77529 7.87653 2.98663L6.15184 3.96587C5.77253 4.18123 5.58287 4.28891 5.51678 4.44515C5.45068 4.6014 5.51987 4.86787 5.65825 5.4008C6.16137 7.3385 4.93972 9.37763 2.98902 9.9036C2.46712 10.0443 2.20617 10.1147 2.10308 10.2492C2 10.3838 2 10.6003 2 11.0332V12.9669C2 13.3998 2 13.6163 2.10308 13.7508C2.20615 13.8854 2.46711 13.9558 2.98902 14.0965C4.9394 14.6225 6.16008 16.6616 5.65672 18.5992C5.51829 19.1321 5.44907 19.3985 5.51516 19.5548C5.58126 19.7111 5.77092 19.8188 6.15025 20.0341L7.87495 21.0134C8.24721 21.2247 8.43334 21.3304 8.6004 21.3079C8.76746 21.2854 8.95588 21.0973 9.33271 20.7213C10.7927 19.2644 13.2088 19.2643 14.6689 20.7212C15.0457 21.0973 15.2341 21.2853 15.4012 21.3078C15.5682 21.3303 15.7544 21.2246 16.1266 21.0133L17.8513 20.034C18.2307 19.8187 18.4204 19.711 18.4864 19.5547C18.5525 19.3984 18.4833 19.132 18.3448 18.5991C17.8412 16.6616 19.0609 14.6226 21.011 14.0965Z`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}]],ce=[[`path`,{d:`M9.52393 14.4365L14.437 9.52348`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M21.0162 16.0088H19.0124M16.0068 21.0192V19.0151`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`1`}],[`path`,{d:`M2.98291 7.99188H4.98664M7.99224 2.98149V4.98565`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`2`}],[`path`,{d:`M15.1076 12.5688C16.2476 13.3084 17.4163 13.1111 18.2706 12.2566L21.2649 9.26163C22.2431 8.28329 22.2431 6.69709 21.2649 5.71875L18.2796 2.73282C17.3015 1.75448 15.7156 1.75448 14.7375 2.73282L11.7431 5.72784C11.0414 6.42973 10.6362 7.76376 11.4661 8.91014`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`3`}],[`path`,{d:`M12.569 15.1086C13.3084 16.2489 13.1111 17.4178 12.2569 18.2723L9.26249 21.2673C8.28436 22.2456 6.69849 22.2456 5.72036 21.2673L2.73506 18.2813C1.75693 17.303 1.75693 15.7168 2.73506 14.7385L5.72944 11.7435C6.43119 11.0416 7.76493 10.6363 8.91107 11.4664`,stroke:`currentColor`,strokeLinecap:`round`,strokeLinejoin:`round`,strokeWidth:`1.5`,key:`4`}]],le=[[`path`,{d:`M2 11C2 7.70017 2 6.05025 3.02513 5.02513C4.05025 4 5.70017 4 9 4H10C13.2998 4 14.9497 4 15.9749 5.02513C17 6.05025 17 7.70017 17 11V13C17 16.2998 17 17.9497 15.9749 18.9749C14.9497 20 13.2998 20 10 20H9C5.70017 20 4.05025 20 3.02513 18.9749C2 17.9497 2 16.2998 2 13V11Z`,stroke:`currentColor`,strokeWidth:`1.5`,key:`0`}],[`path`,{d:`M17 8.90585L17.1259 8.80196C19.2417 7.05623 20.2996 6.18336 21.1498 6.60482C22 7.02628 22 8.42355 22 11.2181V12.7819C22 15.5765 22 16.9737 21.1498 17.3952C20.2996 17.8166 19.2417 16.9438 17.1259 15.198L17 15.0941`,stroke:`currentColor`,strokeLinecap:`round`,strokeWidth:`1.5`,key:`1`}],[`circle`,{cx:`11.5`,cy:`9.5`,r:`1.5`,stroke:`currentColor`,strokeWidth:`1.5`,key:`2`}]],ue=r(),G=o(i(),1),K=h();function de({trigger:e,items:t,align:n=`start`,side:r=`bottom`,title:i,header:a,open:o,defaultOpen:s=!1,onOpenChange:c,menuClassName:l,width:u,empty:d=`Nothing here yet`,className:f,"aria-label":p}){let m=(0,G.useId)(),h=`${m}-trigger`,g=`${m}-menu`,_=`${m}-title`,[v,y]=(0,G.useState)(s),x=o??v,S=(0,G.useRef)(null),w=(0,G.useRef)(null),T=(0,G.useRef)(`first`),E=(0,G.useRef)(!x);x||(E.current=!0);let D=(0,G.useRef)(h),O=Array.isArray(t)?t.filter(Boolean):[],k=e=>{e!==x&&(o===void 0&&y(e),c?.(e))},A=()=>me(S.current,w.current),j=e=>{e===`now`&&A()?.focus({preventScroll:!0}),k(!1),e===!0&&he(A())},M=e=>{T.current=e?.detail?`menu`:`first`,k(!x)};(0,G.useEffect)(()=>{let e=A();e&&(e.id||=h,e.hasAttribute(`aria-haspopup`)||e.setAttribute(`aria-haspopup`,`menu`),D.current=e.id)},[]),(0,G.useLayoutEffect)(()=>{let e=w.current;if(!x||!e)return;ge(e);let t=()=>S.current&&Y(e,S.current.getBoundingClientRect(),r,n,6);t(),window.addEventListener(`resize`,t),window.addEventListener(`scroll`,t,!0);let i=typeof ResizeObserver>`u`?null:new ResizeObserver(t);return i?.observe(e),()=>{window.removeEventListener(`resize`,t),window.removeEventListener(`scroll`,t,!0),i?.disconnect(),_e(e)}},[x,r,n]),(0,G.useEffect)(()=>{if(!x)return;let e=w.current?.querySelector(`:scope > .ui-dm__list`),t=T.current;if(!e||!E.current)return;if(t===`menu`)return e.focus({preventScroll:!0});let n=q(e),r=n.find(e=>e.getAttribute(`aria-checked`)===`true`);J((t===`last`?n[n.length-1]:r??n[0])??e)},[x]),(0,G.useEffect)(()=>{if(!x)return;let e=e=>{b(S.current,e.target)||j(!1)};return document.addEventListener(`pointerdown`,e,!0),()=>document.removeEventListener(`pointerdown`,e,!0)});let N=e=>{x||e.key!==`ArrowDown`&&e.key!==`ArrowUp`||b(w.current,e.target)||(e.preventDefault(),T.current=e.key===`ArrowUp`?`last`:`first`,k(!0))},P=e=>{let t=e.relatedTarget;x&&t&&!b(S.current,t)&&j(!1)},F={id:h,"aria-haspopup":`menu`,"aria-expanded":x,"aria-controls":x?g:void 0,onClick:M};return(0,K.jsxs)(`span`,{ref:S,className:[`ui-dm`,f].filter(Boolean).join(` `),onKeyDown:N,onBlur:P,children:[(0,K.jsx)(`style`,{href:`ui-dropdown-menu`,precedence:`default`,children:Se}),e({open:x,toggle:M,triggerProps:F}),x&&(0,K.jsx)(C,{from:()=>S.current,className:[`ui-dm`,f].filter(Boolean).join(` `),children:(0,K.jsxs)(`div`,{ref:w,className:[`ui-dm__panel`,l].filter(Boolean).join(` `),popover:`manual`,"data-side":r,"data-align":n,style:u==null?void 0:{width:u,maxWidth:`calc(100vw - 16px)`},children:[a,i&&(0,K.jsx)(`span`,{className:`ui-dm__title`,id:_,children:i}),(0,K.jsx)(fe,{id:g,items:O,empty:d,labelledBy:i?_:p?void 0:D.current,label:i?void 0:p,onPick:()=>j(!0),onClose:j})]})})]})}function fe({id:e,items:t,empty:n,labelledBy:r,label:i,onPick:a,onClose:o,onBack:s}){let c=(0,G.useId)(),l=(0,G.useRef)(null),[u,d]=(0,G.useState)(null),[f,p]=(0,G.useState)(null),m=(0,G.useRef)(0),h=(0,G.useRef)(null),g=(0,G.useRef)({text:``,at:0});(0,G.useEffect)(()=>()=>window.clearTimeout(m.current),[]);let _=()=>{window.clearTimeout(m.current),h.current=null},v=(e,t,n)=>{window.clearTimeout(m.current),h.current=n,m.current=window.setTimeout(()=>{h.current=null,e()},t)},y=e=>l.current?.querySelector(`:scope > [data-index="${e}"]`)??null,b=(e,t)=>{_(),p(n=>n?.index===e?t?{index:e,focus:t}:n:{index:e,focus:t}),t&&f?.index===e&&J(q(document.getElementById(`${c}-sub`)?.querySelector(`.ui-dm__list`)??null)[0])},x=()=>{let e=f?.index;p(null),e!=null&&J(y(e))},S=(e,n)=>{let r=t[e];r&&!r.disabled&&(r.submenu?!n&&f?.index===e&&!f.focus?p(null):b(e,n):(r.onSelect?.(),r.keepOpen||a()))},C=e=>{let n=Date.now();g.current.text=n-g.current.at>700?e:g.current.text+e,g.current.at=n;let r=g.current.text.toLowerCase(),i=q(l.current),a=i.indexOf(document.activeElement),o=r.length===1?a+1:Math.max(a,0);for(let e=0;e<i.length;e++){let n=i[(o+e)%i.length];if((t[Number(n.dataset.index)]?.label??``).toLowerCase().startsWith(r))return J(n)}},w=e=>{let n=q(l.current),r=n.indexOf(document.activeElement),i=r>=0?Number(n[r].dataset.index):-1,a=i>=0?t[i]:void 0,c=()=>{e.preventDefault(),e.stopPropagation()},u=e=>{c(),f&&p(null),n.length&&J(n[(e+n.length)%n.length])};switch(e.key){case`ArrowDown`:return u(r+1);case`ArrowUp`:return u(r<0?-1:r-1);case`Home`:case`PageUp`:return u(0);case`End`:case`PageDown`:return u(-1);case`ArrowRight`:a?.submenu&&(c(),b(i,!0));return;case`ArrowLeft`:s&&(c(),s());return;case`Escape`:return c(),s?s():o(`now`);case`Enter`:case` `:return c(),e.key===` `&&Date.now()-g.current.at<700?C(` `):S(i,!0);case`Tab`:return o(`now`);default:e.key.length!==1||e.metaKey||e.ctrlKey||e.altKey||(c(),C(e.key))}},T=e=>{let t=e.target;if(t===l.current||t.parentElement!==l.current)return d(null);d({top:t.offsetTop,height:t.offsetHeight,danger:t.hasAttribute(`data-danger`)})},E=e=>{let t=e.relatedTarget;t&&t.parentElement===l.current||d(null)},D=f?t[f.index]?.submenu:void 0;return(0,K.jsxs)(K.Fragment,{children:[(0,K.jsxs)(`div`,{ref:l,id:e,className:`ui-dm__list`,role:`menu`,"aria-orientation":`vertical`,"aria-labelledby":r,"aria-label":i,tabIndex:-1,onKeyDown:w,onFocus:T,onBlur:E,onPointerLeave:()=>{_(),l.current?.contains(document.activeElement)&&document.activeElement!==l.current&&l.current?.focus({preventScroll:!0})},children:[u&&(0,K.jsx)(`span`,{className:`ui-dm__glow`,"aria-hidden":`true`,"data-danger":u.danger||void 0,style:{transform:`translateY(${u.top}px)`,height:u.height}}),t.length===0&&(0,K.jsx)(`span`,{className:`ui-dm__empty`,children:n}),t.map((e,t)=>{let n=e.checked!==void 0&&!e.submenu,r=n?e.type===`checkbox`?`menuitemcheckbox`:`menuitemradio`:`menuitem`,i=f?.index===t;return(0,K.jsxs)(G.Fragment,{children:[e.divider&&t>0&&(0,K.jsx)(`span`,{className:`ui-dm__sep`,role:`separator`}),(0,K.jsxs)(`div`,{className:`ui-dm__item`,role:r,tabIndex:-1,"data-index":t,"aria-checked":n?!!e.checked:void 0,"aria-disabled":e.disabled||void 0,"aria-haspopup":e.submenu?`menu`:void 0,"aria-expanded":e.submenu?i:void 0,"aria-controls":e.submenu&&i?`${c}-sub-list`:void 0,"data-danger":e.danger||void 0,"data-rich":e.description?``:void 0,"data-open":i||void 0,onPointerDown:e=>e.preventDefault(),onPointerMove:n=>{let r=n.currentTarget;e.disabled?document.activeElement!==l.current&&l.current?.focus({preventScroll:!0}):(document.activeElement!==r&&r.focus({preventScroll:!0}),e.submenu?i?_():h.current!==t&&v(()=>b(t,!1),90,t):f?h.current!==-1&&v(()=>p(null),220,-1):_())},onClick:e=>S(t,e.detail===0),children:[(e.logo||e.icon)&&(0,K.jsx)(`span`,{className:`ui-dm__icon`,"data-logo":e.logo?``:void 0,"aria-hidden":`true`,children:e.logo??(0,K.jsx)(ye,{icon:e.icon})}),(0,K.jsxs)(`span`,{className:`ui-dm__label`,children:[(0,K.jsx)(`span`,{className:`ui-dm__text`,title:e.label,children:e.label}),e.description&&(0,K.jsx)(`span`,{className:`ui-dm__desc`,title:e.description,children:e.description})]}),e.shortcut&&(0,K.jsx)(`kbd`,{className:`ui-dm__kbd`,children:e.shortcut}),e.submenu&&(0,K.jsx)(`span`,{className:`ui-dm__more`,"aria-hidden":`true`,children:(0,K.jsx)(be,{})}),n&&(0,K.jsx)(`span`,{className:`ui-dm__check`,"aria-hidden":`true`,children:e.checked&&(0,K.jsx)(xe,{})})]})]},`${t}-${e.label}`)})]}),f&&D&&(0,K.jsx)(pe,{id:`${c}-sub`,listId:`${c}-sub-list`,row:()=>y(f.index),items:D,focus:f.focus,label:t[f.index]?.label,onEnter:()=>_(),onBack:x,onPick:a,onClose:o})]})}function pe({id:e,listId:t,row:n,items:r,focus:i,label:a,onEnter:o,onBack:s,onPick:c,onClose:l}){let u=(0,G.useRef)(null);return(0,G.useLayoutEffect)(()=>{let e=u.current;if(!e)return;ge(e);let t=()=>{let t=n()?.getBoundingClientRect();t&&Y(e,new DOMRect(t.left-4,t.top-4,t.width+8,t.height+8),`right`,`start`,4)};return t(),window.addEventListener(`resize`,t),window.addEventListener(`scroll`,t,!0),()=>{window.removeEventListener(`resize`,t),window.removeEventListener(`scroll`,t,!0),_e(e)}},[]),(0,G.useEffect)(()=>{i&&J(q(u.current?.querySelector(`.ui-dm__list`)??null)[0])},[i]),(0,K.jsx)(C,{from:n,className:`ui-dm`,children:(0,K.jsx)(`div`,{ref:u,id:e,className:`ui-dm__panel`,"data-sub":``,popover:`manual`,onPointerEnter:o,children:(0,K.jsx)(fe,{id:t,items:r,label:a,onPick:c,onClose:l,onBack:s})})})}var q=e=>e?[...e.querySelectorAll(`:scope > [role^="menuitem"]:not([aria-disabled="true"])`)]:[];function J(e){e&&(e.focus({preventScroll:!0}),e.scrollIntoView?.({block:`nearest`}))}function me(e,t){if(!e)return null;let n=e.querySelectorAll(`button, [href], input, [tabindex]`);for(let e of n)if(!t?.contains(e))return e;return null}var he=e=>window.setTimeout(()=>{let t=document.activeElement;e?.isConnected&&(!t||t===document.body)&&e.focus({preventScroll:!0})});function ge(e){g(e)}function _e(e){`hidePopover`in e&&e.isConnected&&e.matches(`:popover-open`)&&e.hidePopover()}function Y(e,t,n,r,i){e.style.setProperty(`--ui-dm-trigger-w`,`${Math.round(t.width)}px`);let a=document.documentElement.clientWidth||window.innerWidth,o=window.innerHeight;e.style.maxHeight=``;let s=e.offsetWidth,c=e.offsetHeight,l={bottom:o-t.bottom-i-8,top:t.top-i-8,right:a-t.right-i-8,left:t.left-i-8},u={top:`bottom`,bottom:`top`,left:`right`,right:`left`},d=n,f=r,p,m,h=d===`top`||d===`bottom`;if(l[d]<(h?c:s)&&l[u[d]]>l[d]&&(d=u[d]),!h&&l[d]<s)d=`bottom`,p=t.bottom-2,m=Math.min(Math.max(8,t.left+16),a-8-s),e.style.maxHeight=`${Math.max(120,o-p-8)}px`;else if(d===`top`||d===`bottom`){let n=Math.min(c,Math.max(120,l[d]));p=d===`bottom`?t.bottom+i:t.top-i-n,m=f===`start`?t.left:t.right-s,f===`start`&&m+s>a-8&&t.right-s>=8?(f=`end`,m=t.right-s):f===`end`&&m<8&&t.left+s<=a-8&&(f=`start`,m=t.left),m=Math.min(Math.max(8,m),a-8-s),c>n&&(e.style.maxHeight=`${n}px`)}else m=d===`right`?t.right+i:t.left-i-s,p=f===`start`?t.top:t.bottom-c,p+c>o-8&&(p=Math.max(8,o-8-c)),p<8&&(p=8),c>o-16&&(e.style.maxHeight=`${o-16}px`);e.style.top=`${Math.round(p)}px`,e.style.left=`${Math.round(m)}px`,e.dataset.side=d,e.dataset.align=f}var ve=e=>Array.isArray(e)&&e.length>0&&e.every(e=>Array.isArray(e)&&typeof e[0]==`string`);function ye({icon:e}){return ve(e)?(0,K.jsx)(`svg`,{viewBox:`0 0 24 24`,fill:`none`,focusable:`false`,children:e.map(([e,{key:t,...n}],r)=>(0,G.createElement)(e,{...n,key:String(t??r)}))}):(0,K.jsx)(K.Fragment,{children:e})}function be(){return(0,K.jsx)(`svg`,{viewBox:`0 0 24 24`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.5`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,K.jsx)(`path`,{d:`M9 6s6 4.42 6 6-6 6-6 6`})})}function xe(){return(0,K.jsx)(`svg`,{viewBox:`0 0 24 24`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.8`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,K.jsx)(`path`,{className:`ui-dm__tick`,d:`M5 14 8.5 17.5 19 6.5`,pathLength:1})})}var Se=`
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
`;function Ce({options:e,value:t,defaultValue:n,onChange:r,size:i=`md`,variant:a=`tray`,fullWidth:o=!1,kind:s=`radio`,disabled:c=!1,"aria-label":l,"aria-labelledby":u,className:d}){let f=(0,G.useMemo)(()=>{let t=new Set;return(Array.isArray(e)?e:[]).filter(e=>!e||e.value==null||t.has(String(e.value))?!1:(t.add(String(e.value)),!0))},[e]),p=i===`sm`||i===`lg`?i:`md`,m=a===`underline`?a:`tray`,[h,g]=(0,G.useState)(()=>n??f.find(e=>!e.disabled)?.value),_=t===void 0?h:t,v=(0,G.useRef)(null),y=(0,G.useRef)(null),b=(0,G.useRef)(null),x=(0,G.useRef)(null),S=(0,G.useRef)(_);S.current=_;let C=(0,G.useRef)(!1),w=(0,G.useRef)(0),T=(0,G.useRef)(void 0),E=(0,G.useRef)(null),D=()=>Array.from(b.current?.querySelectorAll(`:scope > .ui-seg__opt`)??[]),O=f.findIndex(e=>e.value===_),k=O>=0?O:f.findIndex(e=>!e.disabled),A=e=>{let n=f.find(t=>t.value===e);!n||n.disabled||c||e===S.current||(S.current=e,t===void 0&&g(e),r?.(e))},j=()=>{let e=D();if(!e.length||!b.current)return;let t=getComputedStyle(e[0]),n=parseFloat(t.paddingLeft)+parseFloat(t.paddingRight),r=e.map(e=>e.firstElementChild.offsetWidth+n);o?(b.current.style.setProperty(`--ui-seg-min`,`${Math.max(...r)}px`),e.forEach(e=>e.style.width=``)):e.forEach((e,t)=>e.style.width=`${r[t]}px`)},M=e=>{let t=b.current,n=x.current;if(!t||!n)return;let r=t.querySelector(`:scope > .ui-seg__opt[data-active]`);if(!r||!r.offsetWidth){n.style.opacity=`0`;return}let i=r.offsetLeft,a=r.offsetWidth;if(m===`underline`){let e=r.firstElementChild;i+=e.offsetLeft,a=e.offsetWidth}let o=!n.dataset.ready||!e&&!C.current,s=parseFloat(n.style.left)||0;!o&&i!==s&&(n.dataset.dir=i>s?`right`:`left`),o&&(n.style.transition=`none`),n.style.opacity=`1`,n.style.left=`${i}px`,n.style.right=`${t.clientWidth-i-a}px`,o&&(n.dataset.ready=`1`,n.offsetWidth,n.style.transition=``)},N=()=>{let e=y.current;if(!e)return;let t=e.scrollWidth-e.clientWidth;v.current?.toggleAttribute(`data-overflow`,t>1),e.style.setProperty(`--ui-seg-fade-l`,e.scrollLeft>1?`24px`:`0px`),e.style.setProperty(`--ui-seg-fade-r`,e.scrollLeft<t-1?`24px`:`0px`)},P=e=>{let t=y.current,n=b.current,r=n?.querySelector(`:scope > .ui-seg__opt[data-active]`);if(!t||!n||!r||t.scrollWidth<=t.clientWidth+1)return;let i=n.offsetLeft+r.offsetLeft-(t.clientWidth-r.offsetWidth)/2;t.scrollTo({left:Math.max(0,i),behavior:e?`smooth`:`auto`})};(0,G.useLayoutEffect)(()=>{let e=b.current,t=y.current;if(!e||!t)return;let n=()=>{j(),M(!1),N()};n();let r=requestAnimationFrame(()=>v.current?.setAttribute(`data-ready`,``)),i=0,a=new ResizeObserver(()=>{cancelAnimationFrame(i),i=requestAnimationFrame(n)});return a.observe(t),a.observe(e),e.querySelectorAll(`.ui-seg__opt, .ui-seg__content`).forEach(e=>a.observe(e)),()=>{a.disconnect(),cancelAnimationFrame(i),cancelAnimationFrame(r)}},[f.length,o,m,p]),(0,G.useLayoutEffect)(()=>{if(T.current===_)return;let e=T.current===void 0;T.current=_,e||(C.current=!0,clearTimeout(w.current),w.current=window.setTimeout(()=>C.current=!1,440)),M(!e),P(!e);let t=b.current;!e&&t&&t.contains(document.activeElement)&&D()[O]?.focus({preventScroll:!0})},[_]),(0,G.useEffect)(()=>()=>clearTimeout(w.current),[]);let F=e=>{let t=f.filter(e=>!e.disabled);if(!t.length||c)return;let n=s===`radio`?[`ArrowLeft`,`ArrowUp`]:[`ArrowLeft`],r=s===`radio`?[`ArrowRight`,`ArrowDown`]:[`ArrowRight`],i=t.findIndex(e=>e.value===S.current),a;n.includes(e.key)?a=t[(i-1+t.length)%t.length]:r.includes(e.key)?a=t[(i+1)%t.length]:e.key===`Home`?a=t[0]:e.key===`End`&&(a=t[t.length-1]),a&&(e.preventDefault(),A(a.value),D()[f.indexOf(a)]?.focus())},I=e=>{let t=-1,n=1/0;return D().forEach((r,i)=>{let a=r.getBoundingClientRect(),o=e<a.left?a.left-e:e>a.right?e-a.right:0;o<n&&(n=o,t=i)}),f[t]},L=()=>{E.current=null,v.current?.removeAttribute(`data-pressed`)},ee=e=>{if(c||e.button!==0)return;let t=I(e.clientX);if(!t||t.disabled)return;let n=e.pointerType===`touch`,r=!n||t.value===S.current;if(E.current={id:e.pointerId,touch:n,drag:r,x:e.clientX,moved:!1},r&&v.current?.setAttribute(`data-pressed`,``),!n){A(t.value);try{e.currentTarget.setPointerCapture(e.pointerId)}catch{}}},te=e=>{let t=E.current;if(!t||t.id!==e.pointerId||!t.moved&&Math.abs(e.clientX-t.x)<(t.touch?8:3)||(t.moved=!0,!t.drag))return;let n=I(e.clientX);n&&!n.disabled&&A(n.value)},ne=e=>{let t=E.current;if(t&&t.id===e.pointerId){if(t.touch&&!t.moved){let t=I(e.clientX);t&&A(t.value)}L()}},R=s===`tabs`;return(0,K.jsxs)(`div`,{ref:v,className:[`ui-seg`,d].filter(Boolean).join(` `),"data-size":p,"data-variant":m,"data-full":o||void 0,"data-disabled":c||void 0,children:[(0,K.jsx)(`style`,{href:`ui-segmented-control`,precedence:`default`,children:Te}),(0,K.jsx)(`div`,{ref:y,className:`ui-seg__scroller`,onScroll:N,children:(0,K.jsxs)(`div`,{ref:b,className:`ui-seg__track`,role:R?`tablist`:`radiogroup`,"aria-label":l,"aria-labelledby":u,"aria-disabled":c||void 0,"aria-orientation":R?`horizontal`:void 0,onKeyDown:F,onPointerDown:ee,onPointerMove:te,onPointerUp:ne,onPointerCancel:L,onLostPointerCapture:L,children:[(0,K.jsx)(`span`,{ref:x,className:`ui-seg__pill`,"aria-hidden":`true`}),f.map((e,t)=>{let n=t===O,r=e.label??(e.icon?null:String(e.value)),i=we(e.count);return(0,K.jsx)(`button`,{type:`button`,className:`ui-seg__opt`,role:R?`tab`:`radio`,"aria-checked":R?void 0:n,"aria-selected":R?n:void 0,"aria-controls":R?e.controls:void 0,"aria-label":e.ariaLabel,"data-active":n||void 0,disabled:e.disabled||c,tabIndex:t===k?0:-1,onClick:()=>A(e.value),children:(0,K.jsxs)(`span`,{className:`ui-seg__content`,children:[e.icon&&(0,K.jsx)(`span`,{className:`ui-seg__icon`,onErrorCapture:e=>e.target.style.visibility=`hidden`,children:e.icon}),r!=null&&(0,K.jsxs)(`span`,{className:`ui-seg__label`,dir:`auto`,children:[(0,K.jsx)(`span`,{className:`ui-seg__text`,children:r}),(0,K.jsx)(`span`,{className:`ui-seg__text ui-seg__text-bold`,"aria-hidden":`true`,children:r})]}),i!=null&&i!==``&&(0,K.jsx)(`span`,{className:`ui-seg__count`,children:i},String(i)),e.badge!=null&&(0,K.jsx)(`span`,{className:`ui-seg__badge`,children:e.badge})]})},String(e.value))})]})})]})}var we=e=>typeof e==`number`?Number.isFinite(e)?e.toLocaleString(`en-US`):null:e,Te=`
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
`;function Ee({label:e,description:t,placement:n=`start`,size:r=`md`,className:i,id:a,disabled:o,ref:s,"aria-describedby":c,...l}){let u=(0,G.useId)(),d=a??`${u}-input`,f=`${u}-desc`;return(0,K.jsxs)(`div`,{className:[`ui-sw`,i].filter(Boolean).join(` `),"data-placement":n===`end`?`end`:`start`,"data-size":r===`sm`?`sm`:`md`,"data-disabled":o||void 0,children:[(0,K.jsx)(`style`,{href:`ui-switch`,precedence:`default`,children:De}),(0,K.jsxs)(`label`,{className:`ui-sw__row`,htmlFor:d,children:[(0,K.jsxs)(`span`,{className:`ui-sw__control`,children:[(0,K.jsx)(`input`,{...l,ref:s,id:d,type:`checkbox`,role:`switch`,className:`ui-sw__input`,disabled:o,"aria-describedby":[c,t?f:null].filter(Boolean).join(` `)||void 0}),(0,K.jsx)(`span`,{className:`ui-sw__track`,"aria-hidden":`true`,children:(0,K.jsx)(`span`,{className:`ui-sw__thumb`})})]}),(e!=null||t!=null)&&(0,K.jsxs)(`span`,{className:`ui-sw__text`,children:[e!=null&&(0,K.jsx)(`span`,{className:`ui-sw__label`,children:e}),t!=null&&(0,K.jsx)(`span`,{className:`ui-sw__desc`,id:f,children:t})]})]})]})}var De=`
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
`,Oe=e=>e.src===`page`||e.src===`post`,ke={video:c(`视频`),audio:c(`声音`),image:c(`图片`)},Ae=1080,je=t=>t?e(`约{size}`,{size:u(t)}):``;function Me(t){if(t.hls&&t.variants&&t.variants.length>1){let n=t.variants.findIndex(e=>!e.h||e.h<=Ae),r=t.variants.map((e,t)=>({ch:{vi:t},label:e.p,size:je(e.bytes),rec:t===n}));return r.push({ch:{q:`audio`},label:e(`只要声音`),size:``}),r}if(Oe(t)){let n=[];for(let e of t.probe?.qualities??[])e.height&&!n.some(t=>t.height===e.height)&&n.push(e);if(!n.length)return[{ch:{q:`best`},label:e(`最清晰`),size:``,rec:!0},{ch:{q:`720p`},label:`720p`,size:``},{ch:{q:`480p`},label:`480p`,size:``},{ch:{q:`audio`},label:e(`只要声音`),size:``}];let r=[n[0]];for(let e of[1080,720,480]){let t=n.find(t=>(t.height??0)<=e);t&&!r.includes(t)&&r.length<4&&r.push(t)}let i=r.findIndex(e=>(e.height??0)<=Ae);i<0&&(i=0);let a=r.map((e,t)=>({ch:t?{q:`${e.height}p`}:{q:`best`},label:e.label||`${e.height}p`,size:je(e.bytes),rec:t===i}));return a.push({ch:{q:`audio`},label:e(`只要声音`),size:je(t.probe?.audio)}),a}return[]}var Ne=(e,t)=>!!e&&!!t&&e.q===t.q&&e.vi===t.vi&&e.uri===t.uri;function Pe(e,t,n,r){if(!t.length)return-1;let i=n[e.id]??(r&&Oe(e)?{q:r}:null),a=i?t.findIndex(e=>Ne(e.ch,i)):-1;if(a>=0)return a;let o=t.findIndex(e=>e.rec);return o>=0?o:0}function Fe(t,n,r,i,a=!1){let o=n[t.id];if(o){let t=r[o.job];if(!t)return{k:`run`,p:0,busy:!0,text:e(a?`正在交给服务器…`:`正在交给 Captae…`)};if(t.state===`done`)return{k:`done`,job:t};if(t.state===`failed`)return{k:`failed`,job:t};if(t.choose)return{k:`choose`,job:t};if(t.askDir)return{k:`run`,p:0,busy:!0,text:e(`在 Captae 里选保存位置`)};if(Ie(t))return{k:`rec`,job:t};if(t.rec&&(t.state===`run`||t.state===`queue`))return{k:`saving`,job:t};let n=t.size>0?Math.min(.99,t.got/t.size):0;return t.state===`queue`?{k:`run`,p:n,busy:!0,text:e(`排队中`)}:t.state===`pause`?{k:`run`,p:n,busy:!1,text:e(`已暂停`)}:t.phase===`probe`?{k:`run`,p:n,busy:!0,text:e(`正在读取信息`)}:t.phase===`merge`||t.phase===`post`?{k:`run`,p:n,busy:!0,text:e(`快好了，正在生成文件`)}:t.size>0?{k:`run`,p:n,busy:!1,text:e(`正在下载{pct}%`,{pct:Math.round(n*100)})}:{k:`run`,p:n,busy:!0,text:e(`正在下载`)}}let s=i[t.id];return s&&s.found?{k:`got`,check:s}:{k:`idle`}}function Ie(e){let t=e.rec;return!!t&&e.state===`run`&&e.phase===`dl`&&t.until==null&&!t.stopping}function Le(t){let n=[t.now?e(`正在看`):e(ke[t.kind])];t.kind===`image`&&t.dims&&n.push(`${t.dims[0]}×${t.dims[1]}`);let r=t.dur||(t.probe?.duration?S(t.probe.duration):``);return r&&n.push(r),n}function X(e){return Oe(e)||e.hls?``:je(e.size)}function Re(e){return(e||``).replace(/\s*[-|–_]\s*(YouTube|哔哩哔哩.*|bilibili.*)$/i,``).trim()}function Z({label:e,hint:t,error:n,prefix:r,suffix:i,size:a=`md`,optional:o=!1,clearable:s=!1,copyable:c=!1,counter:l=!1,onClear:u,onKeyDown:d,className:f,inputClassName:p,id:m,type:h=`text`,value:g,defaultValue:_,onChange:v,disabled:y,readOnly:b,maxLength:x,ref:S,"aria-describedby":C,...w}){let T=(0,G.useId)(),E=m??`${T}-input`,D=`${T}-message`,O=`${T}-count`,k=(0,G.useRef)(null),[A,j]=(0,G.useState)(String(_??``)),M=g==null?A:String(g),N=h===`password`,[P,F]=(0,G.useState)(!1),[I,L]=(0,G.useState)(!1),ee=(0,G.useRef)(0);(0,G.useEffect)(()=>()=>window.clearTimeout(ee.current),[]);let te=!!n||w[`aria-invalid`]===!0||w[`aria-invalid`]===`true`,ne=Be(n)?n:Be(t)?t:null,R=l&&typeof x==`number`,re=e==null&&!w[`aria-label`]&&!w[`aria-labelledby`]&&typeof w.placeholder==`string`?w.placeholder:void 0;(0,G.useEffect)(()=>{let e=k.current?.form;if(!e||g!==void 0)return;let t=()=>window.setTimeout(()=>j(k.current?.value??``));return e.addEventListener(`reset`,t),()=>e.removeEventListener(`reset`,t)},[g]);let z=s&&!y&&!b&&M.length>0,B=ze.includes(a)?a:`md`,ie=()=>{let e=k.current;e&&(Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,`value`)?.set?.call(e,``),e.dispatchEvent(new Event(`input`,{bubbles:!0})),e.focus(),u?.())},V=async()=>{try{await navigator.clipboard.writeText(M)}catch{k.current?.select();return}L(!0),window.clearTimeout(ee.current),ee.current=window.setTimeout(()=>L(!1),1600)};return(0,K.jsxs)(`div`,{className:[`ui-tf`,f].filter(Boolean).join(` `),"data-size":B,"data-invalid":te||void 0,"data-disabled":y||void 0,"data-readonly":b||void 0,children:[(0,K.jsx)(`style`,{href:`ui-text-field`,precedence:`default`,children:Ge}),e!=null&&(0,K.jsxs)(`div`,{className:`ui-tf__head`,children:[(0,K.jsx)(`label`,{className:`ui-tf__label`,htmlFor:E,children:e}),o&&(0,K.jsx)(`span`,{className:`ui-tf__optional`,children:`Optional`})]}),(0,K.jsxs)(`div`,{className:`ui-tf__box`,onPointerDown:e=>{e.target===k.current||e.target.closest(`button`)||(e.preventDefault(),k.current?.focus())},children:[r!=null&&(0,K.jsx)(`span`,{className:`ui-tf__affix`,"data-side":`start`,children:typeof r==`string`?(0,K.jsx)(`span`,{className:`ui-tf__affix-text`,children:r}):r}),(0,K.jsx)(`input`,{...w,ref:e=>{k.current=e,typeof S==`function`?S(e):S&&(S.current=e)},id:E,className:[`ui-tf__input`,p].filter(Boolean).join(` `),type:N&&P?`text`:h,value:g,defaultValue:_,disabled:y,readOnly:b,maxLength:x,"aria-label":w[`aria-label`]??re,"aria-invalid":te||void 0,"aria-describedby":[C,ne?D:null,R?O:null].filter(Boolean).join(` `)||void 0,dir:w.dir??`auto`,"data-revealed":N?P?`true`:`false`:void 0,onKeyDown:e=>{e.key===`Escape`&&z&&(e.preventDefault(),ie()),d?.(e)},onChange:e=>{g===void 0&&j(e.target.value),v?.(e)}}),i!=null&&(0,K.jsx)(`span`,{className:`ui-tf__affix`,"data-side":`end`,children:i}),z&&(0,K.jsx)(`button`,{type:`button`,className:`ui-tf__action`,"aria-label":`Clear`,tabIndex:-1,onClick:ie,children:(0,K.jsx)(Q,{})}),N&&!y&&(0,K.jsx)(`button`,{type:`button`,className:`ui-tf__action`,"aria-label":P?`Hide password`:`Show password`,"aria-pressed":P,onClick:()=>F(e=>!e),children:(0,K.jsx)(`span`,{className:`ui-tf__swap`,children:P?(0,K.jsx)(He,{}):(0,K.jsx)(Ve,{})},P?`hide`:`show`)}),c&&(0,K.jsx)(`button`,{type:`button`,className:`ui-tf__action`,"data-copied":I||void 0,"aria-label":I?`Copied`:`Copy`,onClick:V,disabled:y||!M,children:(0,K.jsx)(`span`,{className:`ui-tf__swap`,children:I?(0,K.jsx)(We,{}):(0,K.jsx)(Ue,{})},I?`done`:`copy`)}),c&&(0,K.jsx)(`span`,{className:`ui-tf__sr`,role:`status`,children:I?`Copied`:``})]}),(ne||R)&&(0,K.jsxs)(`div`,{className:`ui-tf__foot`,children:[(0,K.jsx)(`p`,{className:`ui-tf__message`,id:D,dir:`auto`,"aria-live":Be(n)?`polite`:void 0,children:ne},Be(n)?`error`:`hint`),R&&(0,K.jsxs)(`span`,{className:`ui-tf__count`,id:O,"data-full":M.length===x||void 0,"data-over":M.length>x||void 0,children:[M.length,`/`,x]})]})]})}var ze=[`sm`,`md`,`lg`],Be=e=>e!=null&&typeof e!=`boolean`&&e!==``;function Q(){return(0,K.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`currentColor`,"aria-hidden":`true`,children:(0,K.jsx)(`path`,{d:`M12 2.25c-5.385 0-9.75 4.365-9.75 9.75s4.365 9.75 9.75 9.75 9.75-4.365 9.75-9.75S17.385 2.25 12 2.25Zm3.53 12.22a.75.75 0 1 1-1.06 1.06L12 13.06l-2.47 2.47a.75.75 0 0 1-1.06-1.06L10.94 12 8.47 9.53a.75.75 0 0 1 1.06-1.06L12 10.94l2.47-2.47a.75.75 0 1 1 1.06 1.06L13.06 12l2.47 2.47Z`})})}function Ve(){return(0,K.jsxs)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.6`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:[(0,K.jsx)(`path`,{d:`M21.544 11.045C21.848 11.471 22 11.685 22 12c0 .316-.152.529-.456.955C20.178 14.871 16.689 19 12 19c-4.69 0-8.178-4.13-9.544-6.045C2.152 12.529 2 12.315 2 12c0-.316.152-.529.456-.955C3.822 9.129 7.311 5 12 5c4.69 0 8.178 4.13 9.544 6.045Z`}),(0,K.jsx)(`path`,{d:`M15 12a3 3 0 1 0-6 0 3 3 0 0 0 6 0Z`})]})}function He(){return(0,K.jsxs)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.6`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:[(0,K.jsx)(`path`,{d:`M19.439 15.439c.996-.91 1.719-1.82 2.105-2.36.304-.426.456-.64.456-.955 0-.316-.152-.529-.456-.955C20.178 9.253 16.689 5.124 12 5.124c-.908 0-1.77.155-2.582.418M6.74 6.869c-2.09 1.267-3.6 3.083-4.284 4.04-.304.426-.456.64-.456.955 0 .316.152.529.456.955C3.822 14.735 7.311 18.864 12 18.864c2.008 0 3.786-.757 5.26-1.746`}),(0,K.jsx)(`path`,{d:`M9.858 10a2.98 2.98 0 0 0-.858 2.124 3 3 0 0 0 5.124 2.12M3 3l18 18`})]})}function Ue(){return(0,K.jsxs)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.6`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:[(0,K.jsx)(`path`,{d:`M9 15c0-2.828 0-4.243.879-5.121C10.757 9 12.172 9 15 9h1c2.828 0 4.243 0 5.121.879C22 10.757 22 12.172 22 15v1c0 2.828 0 4.243-.879 5.121C20.243 22 18.828 22 16 22h-1c-2.828 0-4.243 0-5.121-.879C9 20.243 9 18.828 9 16v-1Z`}),(0,K.jsx)(`path`,{d:`M17 9c-.003-2.957-.047-4.489-.908-5.538a4 4 0 0 0-.554-.554C14.43 2 12.788 2 9.5 2c-3.287 0-4.931 0-6.038.908a4 4 0 0 0-.554.554C2 4.57 2 6.212 2 9.5c0 3.287 0 4.931.908 6.038a4 4 0 0 0 .554.554c1.05.86 2.58.906 5.538.908`})]})}function We(){return(0,K.jsx)(`svg`,{viewBox:`0 0 24 24`,width:`16`,height:`16`,fill:`none`,stroke:`currentColor`,strokeWidth:`1.8`,strokeLinecap:`round`,strokeLinejoin:`round`,"aria-hidden":`true`,children:(0,K.jsx)(`path`,{className:`ui-tf__check`,d:`M5 12.5 9.5 17 19 7`,pathLength:1})})}var Ge=`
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
`;function Ke(e){let t=e.trim();if(!t)return null;try{let e=new URL(/^https?:\/\//i.test(t)?t:`https://${t}`);return!/^https?:$/.test(e.protocol)||e.username||e.password?null:e.hostname.includes(`.`)||e.hostname===`localhost`||e.hostname.startsWith(`[`)?e.origin:null}catch{return null}}function $({title:t,onBack:n,children:r}){return(0,K.jsxs)(`section`,{className:`xp-sub`,"aria-label":t,children:[(0,K.jsxs)(`div`,{className:`xp-sub-h`,children:[(0,K.jsx)(p,{icon:ne,label:e(`返回§插件面板里回到上一块`),size:`sm`,onClick:n}),(0,K.jsx)(`b`,{children:t})]}),r]})}function qe({onAdd:t}){return(0,K.jsxs)(`button`,{type:`button`,className:`xp-entry`,onClick:t,children:[(0,K.jsxs)(`span`,{children:[(0,K.jsx)(`b`,{children:e(`连接我的 Captae 服务器`)}),(0,K.jsx)(`small`,{children:e(`自己部署了 Captae 的话，网页上的视频可以直接发到那里下`)})]}),(0,K.jsx)(w,{icon:N,size:14})]})}function Je({initial:t=``,error:n,busy:r,onBack:i,onConnect:a}){let[o,s]=(0,G.useState)(t),c=Ke(o);return(0,K.jsx)($,{title:e(`我的 Captae 服务器`),onBack:i,children:(0,K.jsxs)(`div`,{className:`xp-form`,children:[(0,K.jsx)(Z,{label:e(`服务器地址`),placeholder:`https://captae.example.com`,value:o,inputClassName:`mono`,spellCheck:!1,autoComplete:`off`,autoFocus:!0,error:n??(o.trim()&&!c?e(`这不像一个网址§插件面板里填服务器地址`):void 0),onChange:e=>s(e.target.value),onKeyDown:e=>e.key===`Enter`&&c&&a(c)}),(0,K.jsx)(`p`,{className:`xp-p`,children:e(`点「连接」以后这里会显示一个配对码，再打开服务器的页面：登录一次，核对配对码，点「允许」。`)}),c?.startsWith(`http:`)&&(0,K.jsx)(`p`,{className:`xp-p`,children:e(`这个地址没有加密（http）：只在自己家的网络里这样连。`)}),(0,K.jsx)(I,{className:`cp-pill`,disabled:!c,loading:r,onClick:()=>c&&a(c),children:e(r?`正在找这台服务器…`:`连接§连接我的 Captae 服务器的按钮`)})]})})}function Ye({srv:t,busy:n,onOpen:r,onCancel:i}){return(0,K.jsx)($,{title:e(`我的 Captae 服务器`),onBack:i,children:(0,K.jsxs)(`div`,{className:`xp-form`,children:[(0,K.jsx)(`h2`,{className:`xp-ask`,children:t.opened?e(`在服务器的页面上点「允许」`):e(`记下这个配对码，再打开服务器的页面`)}),(0,K.jsxs)(`div`,{className:`xp-pair`,role:`group`,"aria-label":e(`配对码`),children:[(0,K.jsx)(`span`,{children:e(`配对码`)}),(0,K.jsx)(`code`,{className:`mono num`,children:t.code})]}),(0,K.jsx)(`p`,{className:`xp-p`,children:e(`服务器（{host}）的页面上会显示同一个配对码。两边一样才点「允许」。`,{host:t.host})}),(0,K.jsxs)(`div`,{className:`xp-acts`,children:[(0,K.jsx)(I,{variant:`secondary`,className:`cp-pill`,onClick:i,children:e(`取消`)}),(0,K.jsx)(I,{className:`cp-pill`,loading:n,onClick:r,children:t.opened?e(`再打开一次`):e(`打开服务器的页面`)})]}),t.opened&&(0,K.jsx)(`p`,{className:`xp-p`,children:e(`点了「允许」以后这里会自己连上，最多等 10 分钟。`)})]})})}function Xe({srv:t,dest:n,local:r,onDest:i,onRetry:a,onOpen:o,onReconnect:s,onForget:c}){let l=t.st===`ok`,u=t.st===`revoked`;return(0,K.jsxs)(`section`,{className:`xp-srv`,"aria-label":e(`我的 Captae 服务器`),children:[(0,K.jsxs)(`div`,{className:`xp-srv-h`,children:[(0,K.jsx)(`span`,{className:`cp-live`,"data-off":!l||void 0,"data-tone":l?void 0:`warn`}),(0,K.jsxs)(`span`,{className:`who`,children:[(0,K.jsx)(`b`,{className:`mono`,title:t.url,children:t.host}),(0,K.jsx)(`small`,{children:l?[e(`我的服务器`),t.free?e(`还剩{size}`,{size:t.free}):``].filter(Boolean).join(` · `):e(u?`服务器上撤销了这个浏览器的连接。要接着用，重新连接一次`:`连不上。服务器可能关着，或者这台电脑断网了`)})]}),(0,K.jsxs)(`span`,{className:`acts`,children:[l?(0,K.jsxs)(`button`,{type:`button`,className:`xp-link`,onClick:o,children:[e(`打开`),(0,K.jsx)(w,{icon:N,size:13})]}):u?(0,K.jsx)(I,{size:`sm`,variant:`secondary`,onClick:s,children:e(`重新连接`)}):(0,K.jsx)(I,{size:`sm`,variant:`secondary`,icon:(0,K.jsx)(w,{icon:F,size:14}),onClick:a,children:e(`再试一次`)}),(0,K.jsx)(de,{align:`end`,"aria-label":e(`这台服务器的更多操作`),items:[{label:e(`断开这台服务器`),description:e(`这个浏览器不再把下载交给它`),icon:ce,danger:!0,onSelect:c}],trigger:({triggerProps:t})=>(0,K.jsx)(p,{icon:oe,label:e(`更多`),size:`sm`,...t})})]})]}),r?(0,K.jsxs)(`div`,{className:`xp-dest`,children:[(0,K.jsx)(`span`,{id:`xp-dest-l`,children:e(`下载到`)}),(0,K.jsx)(Ce,{"aria-labelledby":`xp-dest-l`,size:`sm`,value:l?n:`local`,onChange:i,options:[{value:`local`,label:e(`这台电脑`)},{value:`server`,label:e(`我的服务器`),disabled:!l}]})]}):l?(0,K.jsx)(`p`,{className:`xp-dest-only`,children:e(`这台电脑上没有 Captae，下载都交给服务器`)}):(0,K.jsx)(`p`,{className:`xp-dest-only`,children:e(u?`这台电脑上没有 Captae，重新连上 {host} 以前下载不了`:`这台电脑上没有 Captae，{host} 连上以前下载不了`,{host:t.host})})]})}function Ze({given:t,onAsk:n}){return(0,K.jsxs)(`div`,{className:`cp-set-row xp-ck`,children:[(0,K.jsxs)(`div`,{children:[(0,K.jsx)(`b`,{children:e(`把这个网站的登录状态交给服务器`)}),(0,K.jsx)(`small`,{children:t?e(`{day}交过，再交一次会换成新的`,{day:T(t)}):e(`服务器下载要登录才能看的视频时用`)})]}),(0,K.jsx)(I,{size:`sm`,variant:`secondary`,onClick:n,children:e(t?`再交一次`:`交上去…`)})]})}function Qe({site:t,count:n,host:r,busy:i,onBack:a,onSend:o}){return(0,K.jsx)($,{title:e(`交登录状态`),onBack:a,children:(0,K.jsxs)(`div`,{className:`xp-form`,children:[(0,K.jsx)(`h2`,{className:`xp-ask`,children:e(`把 {site} 的登录状态交给你的服务器？`,{site:t})}),(0,K.jsxs)(`ul`,{className:`xp-points`,children:[(0,K.jsxs)(`li`,{children:[(0,K.jsx)(`b`,{children:e(`交的是什么`)}),e(`这个网站存在浏览器里的登录信息（cookies），一共{n}条。别的网站的不交`,{n})]}),(0,K.jsxs)(`li`,{children:[(0,K.jsx)(`b`,{children:e(`交给谁`)}),e(`只发给 {host}，不经过别的地方`,{host:r})]}),(0,K.jsxs)(`li`,{children:[(0,K.jsx)(`b`,{children:e(`拿去做什么`)}),e(`服务器下载这个网站要登录才能看的视频时带上。在服务器的「设置 › 已登录的网站」里随时能删`)]})]}),(0,K.jsxs)(`div`,{className:`xp-acts`,children:[(0,K.jsx)(I,{variant:`secondary`,className:`cp-pill`,onClick:a,children:e(`取消`)}),(0,K.jsx)(I,{className:`cp-pill`,loading:i,onClick:o,children:e(`交给服务器`)})]})]})})}var $e=[],et=/HOST_MISSING|HOST_BROKEN|APP_NOT_RUNNING|HOST_GONE|TIMEOUT/,tt=/SRV_OFFLINE|SRV_REVOKED/;function nt(e){let t=[`${e}/*`];try{let n=new URL(e);n.protocol===`http:`&&!n.hostname.startsWith(`[`)&&t.push(`https://${n.hostname}/*`)}catch{}return t}async function rt(e){if(!O||typeof chrome>`u`||!chrome.permissions)return!0;let t={origins:nt(e)};try{return await chrome.permissions.contains(t)?!0:await chrome.permissions.request(t)}catch{return!0}}var it=(()=>{let e=O?null:new URLSearchParams(location.search).get(`os`);return e===`mac`||e===`win`||e===`linux`?e:/Mac/.test(navigator.platform)?`mac`:/Win/.test(navigator.platform)?`win`:`linux`})(),at=c(it===`mac`?`没能打开 Captae。在「应用程序」里打开它，再点一次。`:it===`win`?`没能打开 Captae。从开始菜单打开它，再点一次。`:`没能打开 Captae。从应用列表里打开它，再点一次。`),ot=c(it===`mac`?`打开 Captae（在「应用程序」里）。`:it===`win`?`打开 Captae（在开始菜单里）。`:`打开 Captae（在应用列表里）。`),st=`https://github.com/sol1560/Captae/releases/latest`,ct=c(it===`mac`?`打开 Captae 的安装包，把 Captae 拖进「Applications」。`:it===`win`?`运行 Captae 的安装程序。`:`安装 Captae（.deb 包或 AppImage）。`);function lt(){let[t,n]=(0,G.useState)(null),[r,i]=(0,G.useState)(``),[a,o]=(0,G.useState)({}),[s,c]=(0,G.useState)({}),[u,d]=(0,G.useState)({}),[p,h]=(0,G.useState)({}),[g,_]=(0,G.useState)({}),[v,y]=(0,G.useState)(`all`),[b,x]=(0,G.useState)(``),[S,C]=(0,G.useState)(!1),T=O?null:new URLSearchParams(location.search),[E,D]=(0,G.useState)(T?.get(`view`)||`main`),[k,M]=(0,G.useState)(!1),[P,F]=(0,G.useState)(()=>T?.has(`adderr`)?e(`这个地址上没有找到 Captae 服务器。检查一下地址，或者在浏览器里先打开它看看`):``),[te,ne]=(0,G.useState)(``),[z,B]=(0,G.useState)(null),ie=(0,G.useRef)(0),V=(0,G.useCallback)(async()=>{let t=++ie.current,r=await j({t:`state`});n(r),o(r.dl||{}),h(r.qual||{}),r.srvWait&&j({t:`server-state`}).then(e=>{t===ie.current&&n(t=>t&&{...t,...e,cookies:e.cookies,note:t.note})}).catch(()=>void 0);let i=r.note;return i&&B(i.kind===`connected`?{text:e(`服务器连上了，可以把下载交给它`)}:i.kind===`denied`?{text:e(`你在 {host} 的页面上点了「不允许」，没有连接`,{host:i.host}),warn:!0}:{text:e(`等了 10 分钟没有等到「允许」，这一次连接作废了`,{host:i.host}),warn:!0}),r},[]),oe=t?.server?.st===`pending`&&t.server.opened;(0,G.useEffect)(()=>{if(!oe)return;let e=setInterval(()=>void V().catch(()=>void 0),2e3);return()=>clearInterval(e)},[oe,V]),(0,G.useEffect)(()=>{V().catch(e=>i(e.message))},[V]);let se=t?.conn??null,H=t?.small??$e,U=!!t?.settings.small,W=(0,G.useMemo)(()=>[...t?.items??[],...U?H:[]],[t,H,U]),ce=t?.dest===`server`&&t.server?.st===`ok`,ue=se===`ok`||ce,de=(0,G.useRef)(new Set);(0,G.useEffect)(()=>{if(ue)for(let e of W)de.current.has(e.id)||(de.current.add(e.id),e.small||(j({t:`check`,itemId:e.id}).then(t=>t.found&&d(n=>({...n,[e.id]:t}))).catch(()=>void 0),e.src===`page`&&!e.probe&&j({t:`probe`,itemId:e.id}).then(t=>n(n=>n&&{...n,items:n.items.map(n=>n.id===e.id?{...n,probe:t,name:t.title||n.name,img:n.img||t.thumbnail||void 0}:n)})).catch(()=>void 0)))},[ue,W]);let fe=(0,G.useMemo)(()=>Object.values(a).map(e=>e.job).filter(e=>typeof e==`number`&&e>0),[a]),pe=fe.join(`,`),q=t?.server?.st===`ok`;(0,G.useEffect)(()=>{if(!(se===`ok`||q)||!fe.length)return;let e=!0,t=async()=>{let t=fe;try{let n=await j({t:`jobs`,ids:t});if(!e)return;c(e=>{let t={...e};for(let e of n)t[e.id]=e;return t});let r=new Set(n.map(e=>e.id));o(e=>{let n=Object.entries(e).filter(([,e])=>e.job>0&&t.includes(e.job)&&!r.has(e.job));if(!n.length)return e;let i={...e};for(let[e]of n)delete i[e];return i})}catch{}};t();let n=setInterval(t,800);return()=>{e=!1,clearInterval(n)}},[se,q,pe]);let J=(0,G.useCallback)((t,n)=>{let r=n,i=r.code||r.message||``;tt.test(i)?(V().catch(()=>void 0),t&&_(e=>({...e,[t.id]:r.message}))):et.test(i)?(V().catch(()=>void 0),t&&/TIMEOUT|HOST_GONE/.test(i)&&_(n=>({...n,[t.id]:/TIMEOUT/.test(i)?e(`Captae 一直没回话，可能已经收下了：先看看 Captae 的下载列表`):e(`和 Captae 的连接断了一下，没交出去，再点一次下载`)}))):t&&_(n=>({...n,[t.id]:r.fail?.message||r.message||e(`没办成`)}))},[V]),me=(0,G.useCallback)(e=>{let n=Me(e),r=Pe(e,n,p,t?.settings.qpref);return r>=0?n[r].ch:{}},[p,t?.settings.qpref]),he=(0,G.useCallback)(async e=>{let t=me(e);_(t=>{let n={...t};return delete n[e.id],n}),o(n=>({...n,[e.id]:{job:0,ch:t}}));try{let n=await j({t:`download`,itemId:e.id,ch:t});o(r=>({...r,[e.id]:{job:n.id,ch:t}})),c(e=>({...e,[n.id]:n}))}catch(t){o(t=>{let n={...t};return delete n[e.id],n}),J(e,t)}},[me,J]),ge=(0,G.useCallback)(async e=>{let t=a[e.id];o(t=>{let n={...t};return delete n[e.id],n});try{await j({t:`stop`,itemId:e.id,job:t?.job||void 0})}catch(t){J(e,t)}},[a,J]),_e=(0,G.useCallback)(async e=>{let t=a[e.id];if(t?.job)try{await j({t:`save`,itemId:e.id,job:t.job}),c(e=>{let n=e[t.job];return n?.rec?{...e,[t.job]:{...n,phase:`merge`,rec:{...n.rec,stopping:!0,until:Date.now()}}}:e})}catch(t){let n=t;n.code!==`NOT_RECORDING`&&!/只有正在录制/.test(n.message||``)&&J(e,t)}},[a,J]),Y=(0,G.useCallback)(e=>{j({t:`open`,target:e}).then(()=>l()).catch(e=>J(null,e))},[J]),ve=(0,G.useCallback)((e,t)=>{h(n=>({...n,[e.id]:t.ch})),j({t:`qual`,itemId:e.id,ch:t.ch}).catch(()=>void 0)},[]),ye=(0,G.useCallback)(e=>{A({t:`share-item`,itemId:e.id,name:e.name,img:e.img,dur:e.dur}).catch(()=>j({t:`share`,itemId:e.id})).finally(()=>l())},[]),be=(0,G.useCallback)((e,t)=>{n(n=>n&&{...n,settings:{...n.settings,[e]:t}}),j({t:`settings`,patch:{[e]:t}}).catch(()=>void 0)},[n]),xe=(0,G.useCallback)(e=>{n(t=>t&&t.login?{...t,login:{...t.login,on:e}}:t),j({t:`login`,on:e}).catch(()=>void 0)},[]),Se=(0,G.useCallback)(async e=>{let t=a[e.id];t?.job&&await j({t:`stop`,itemId:e.id,job:t.job}).catch(()=>void 0),he(e)},[a,he]),we=(0,G.useCallback)(async()=>{x(`busy`),await j({t:`open`,target:{}}).catch(()=>void 0);for(let e=0;e<12;e++){if((await V().catch(()=>null))?.conn===`ok`){x(``),C(!0),setTimeout(()=>C(!1),3e3);return}await new Promise(e=>setTimeout(e,800))}x(`fail`)},[V]),Te=(0,G.useCallback)(async t=>{M(!0),F(``),B(null);try{if(!await rt(t))throw Error(e(`浏览器没有让插件访问这个地址，连不了`));let n=await j({t:`server-begin`,url:t});if(n?.url&&n.url!==t&&!await rt(n.url))throw await j({t:`server-cancel`}).catch(()=>void 0),Error(e(`浏览器没有让插件访问这个地址，连不了`));await V(),D(`main`)}catch(t){F(t.message||e(`没办成`))}finally{M(!1)}},[V]),De=(0,G.useCallback)(()=>{M(!0),j({t:`server-open`}).then(()=>V()).catch(t=>F(t.message||e(`没办成`))).finally(()=>M(!1))},[V]),Oe=(0,G.useCallback)(()=>{j({t:`server-cancel`}).catch(()=>void 0).then(()=>V().catch(()=>void 0))},[V]),Ae=(0,G.useCallback)(()=>{j({t:`server-forget`}).catch(()=>void 0).then(()=>V().catch(()=>void 0)).then(()=>B({text:e(`已经断开这台服务器。服务器的「浏览器插件」页里还留着这个浏览器，可以在那里撤销`)}))},[V]),je=(0,G.useCallback)(e=>{n(t=>t&&{...t,dest:e}),j({t:`dest`,dest:e}).catch(()=>void 0).then(()=>V().catch(()=>void 0))},[V]),Ne=(0,G.useCallback)(()=>{j({t:`server-retry`}).then(()=>V()).catch(()=>void 0)},[V]),Ie=(0,G.useCallback)(async()=>{M(!0);try{await j({t:`cookies-send`,site:t?.cookies?.site??``});let n=await V();D(`main`),B({text:e(`{site} 的登录状态已经交给服务器`,{site:n.cookies?.site??``})})}catch(t){D(`main`),B({text:t.message||e(`没办成`),warn:!0}),V().catch(()=>void 0)}finally{M(!1)}},[V,t?.cookies?.site]),Le=(0,G.useMemo)(()=>{let e={};for(let t of W)e[t.id]=Fe(t,a,s,u,ce);return e},[W,a,s,u,ce]);if(r)return(0,K.jsx)(ft,{conn:null,onGear:()=>void 0,children:(0,K.jsx)(m,{bare:!0,icon:null,title:e(`出了点问题`),text:r})});if(!t)return(0,K.jsx)(ft,{conn:null,onGear:()=>void 0,loading:!0});let X=t.server??{st:`none`},Z=t.conn===`ok`,ze=t.localUsable??Z,Be=X.st===`ok`,Q=Be&&t.dest===`server`?`server`:`local`,Ve=()=>`url`in X&&window.open(X.url,`_blank`,`noopener`),He=()=>{`url`in X&&(ne(X.url),F(``),D(`add`))};if(X.st===`pending`)return(0,K.jsxs)(ft,{conn:t.conn,onGear:()=>Y({page:`extension`}),foot:null,children:[(0,K.jsx)(Ye,{srv:X,busy:k,onOpen:De,onCancel:Oe}),P&&(0,K.jsx)(`p`,{className:`xp-p xp-err`,children:P})]});if(E===`add`)return(0,K.jsx)(ft,{conn:t.conn,onGear:()=>Y({page:`extension`}),foot:null,children:(0,K.jsx)(Je,{initial:te||(T?.has(`adderr`)?`captae.example.co`:``),error:P||void 0,busy:k,onBack:()=>D(`main`),onConnect:Te})});if(E===`cookies`&&Be&&t.cookies)return(0,K.jsx)(ft,{conn:t.conn,onGear:()=>Y({page:`extension`}),foot:null,children:(0,K.jsx)(Qe,{site:t.cookies.site,count:t.cookies.count,host:X.host,busy:k,onBack:()=>D(`main`),onSend:Ie})});let Ue=X.st!==`none`&&(0,K.jsx)(Xe,{srv:X,dest:Q,local:ze,onDest:je,onRetry:Ne,onOpen:Ve,onReconnect:He,onForget:Ae}),We=z&&(0,K.jsxs)(`div`,{className:z.warn?`xp-hello xp-stale`:`xp-hello`,role:`status`,children:[(0,K.jsx)(w,{icon:z.warn?ee:R,size:15}),(0,K.jsx)(`span`,{children:z.text})]}),Ge=f(t.page.url||``),Ke=Re(t.page.title)||Ge,$={all:W.length,video:0,audio:0,image:0};for(let e of W)$[e.kind]++;let nt=[`video`,`audio`,`image`].filter(e=>$[e]),it=W.filter(e=>v===`all`||e.kind===v),at=W.filter(e=>Le[e.id]?.k===`idle`),ot=W.filter(e=>Le[e.id]?.k===`run`).length,st=W.filter(e=>Le[e.id]?.k===`rec`||Le[e.id]?.k===`saving`).length;return(0,K.jsx)(ft,{conn:Q===`server`?`ok`:t.conn,label:Q===`server`&&!Z?e(`服务器已连上`):void 0,onGear:()=>Z?Y({page:`extension`}):Ve(),onOpen:()=>Y({}),foot:Q===`server`?(0,K.jsxs)(K.Fragment,{children:[(0,K.jsx)(`span`,{children:e(`下载的东西在你的服务器上`)}),(0,K.jsxs)(`button`,{type:`button`,className:`xp-link`,onClick:Ve,children:[e(`打开服务器`),(0,K.jsx)(w,{icon:N,size:13})]})]}):void 0,children:!Z&&Q!==`server`?(0,K.jsxs)(K.Fragment,{children:[We,/^https?:/.test(t.page.url||``)&&(0,K.jsx)(ut,{title:Ke,sub:Ge,canClone:!1}),(0,K.jsx)(pt,{conn:t.conn,reason:t.reason,waking:b,onWake:we,onRetry:()=>V().catch(()=>void 0)}),X.st===`none`?(0,K.jsx)(qe,{onAdd:()=>D(`add`)}):Ue]}):(0,K.jsxs)(K.Fragment,{children:[We,S&&(0,K.jsxs)(`div`,{className:`xp-hello`,role:`status`,children:[(0,K.jsx)(w,{icon:R,size:15}),e(`Captae 已连上，现在可以下载了`)]}),t.stale&&(0,K.jsxs)(`div`,{className:`xp-hello xp-stale`,role:`status`,children:[(0,K.jsx)(w,{icon:ee,size:15}),(0,K.jsx)(`span`,{children:e(`插件比 Captae {version} 旧，到扩展程序页面点「重新加载」`,{version:t.stale})}),(0,K.jsx)(`button`,{type:`button`,className:`xp-link`,onClick:dt,children:e(`打开`)})]}),(0,K.jsx)(ut,{title:Ke,sub:Ge,found:W.length?e(`在这个页面找到{n}个`,{n:W.length}):void 0,canClone:Z}),W.length?(0,K.jsxs)(K.Fragment,{children:[nt.length>1&&(0,K.jsx)(`div`,{className:`xp-seg`,children:(0,K.jsx)(Ce,{"aria-label":e(`按类型看`),size:`sm`,fullWidth:!0,value:v,onChange:y,options:[{value:`all`,label:e(`全部`),count:$.all},...nt.map(t=>({value:t,label:e(ke[t]),count:$[t]}))]})}),(0,K.jsx)(`ul`,{className:`xp-rows`,"aria-label":e(`这个页面能下载的`),children:it.map(e=>(0,K.jsx)(ht,{it:e,view:Le[e.id],err:g[e.id],loginOff:Q!==`server`&&t.login?.on===!1,canAI:Z,qual:p,qpref:t.settings.qpref,onDownload:he,onRetry:Se,onStop:ge,onSave:_e,onPick:ve,onAI:ye,onOpen:Y},e.id))}),H.length>0&&(v===`all`||v===`image`)&&(0,K.jsx)(gt,{n:H.length,on:U,onToggle:()=>be(`small`,!U)}),(0,K.jsx)(`div`,{className:`xp-all`,children:(0,K.jsx)(I,{className:`cp-pill`,disabled:!at.length,icon:at.length?(0,K.jsx)(w,{icon:re,size:15}):ot||st?(0,K.jsx)(L,{size:14}):(0,K.jsx)(w,{icon:R,size:15}),onClick:async()=>{for(let e of at)await he(e)},children:at.length?e(`全部下载（{n}）`,{n:at.length}):ot?e(`正在下载{n}个…`,{n:ot}):e(st?`正在录直播…`:Q===`server`?`都在服务器上了`:`都在 Captae 里了`)})})]}):(0,K.jsxs)(K.Fragment,{children:[(0,K.jsx)(m,{className:`xp-empty`,bare:!0,icon:le,title:H.length?e(`这个页面只找到小图片`):e(`这个页面没找到能下载的视频或图片`),text:e(Z?`有的网站要先点播放，视频才会出现。手上有链接的话，也可以直接交给 Captae。`:`有的网站要先点播放，视频才会出现。手上有链接的话，也可以打开服务器的网页，粘贴进去下载。`),action:Z?(0,K.jsx)(I,{variant:`secondary`,size:`sm`,icon:(0,K.jsx)(w,{icon:ae,size:15}),onClick:()=>Y({paste:!0}),children:e(`粘贴链接下载`)}):void 0}),H.length>0&&(0,K.jsx)(gt,{n:H.length,on:U,onToggle:()=>be(`small`,!U)})]}),Ue,(0,K.jsxs)(`div`,{className:`xp-opts cp-group`,role:`group`,"aria-label":e(`插件设置`),children:[(0,K.jsx)(`div`,{className:`cp-set-sw`,children:(0,K.jsx)(Ee,{size:`sm`,placement:`end`,label:e(`在网页上显示下载按钮`),checked:t.settings.inj,onChange:e=>be(`inj`,e.target.checked)})}),Q===`server`&&t.cookies?.site&&(0,K.jsx)(Ze,{site:t.cookies.site,given:t.cookies.given,onAsk:()=>D(`cookies`)}),Q!==`server`&&t.login?.site&&(0,K.jsx)(`div`,{className:`cp-set-sw`,children:(0,K.jsx)(Ee,{size:`sm`,placement:`end`,label:e(`带上这个网站的登录状态`),description:e(`要登录才能看的视频也能下`),checked:t.login.on,onChange:e=>xe(e.target.checked)})})]}),X.st===`none`&&(0,K.jsx)(qe,{onAdd:()=>D(`add`)})]})})}function ut({title:t,sub:n,found:r,canClone:i}){let a=e=>{A({t:e}).catch(()=>void 0),l()},[o,s]=(0,G.useState)(!1);return(0,G.useEffect)(()=>{j({t:`magpie`}).then(()=>s(!0),()=>void 0)},[]),(0,K.jsxs)(`section`,{className:`xp-page`,"aria-label":e(`这个网页`),children:[(0,K.jsxs)(`div`,{className:`xp-page-t`,children:[(0,K.jsx)(`strong`,{title:t,children:t}),(0,K.jsxs)(`span`,{children:[(0,K.jsx)(`span`,{className:`h`,children:n}),r&&(0,K.jsx)(`span`,{className:`n`,children:r})]})]}),(0,K.jsx)(de,{align:`end`,"aria-label":e(`存下这个网页`),items:[{label:e(`存成网页`),description:e(`一个 .html，断网也能打开`),icon:ie,onSelect:()=>a(`ctx-page`)},{label:e(`存成 Markdown`),description:e(`只要正文和图片`),icon:H,onSelect:()=>a(`ctx-md`)},{label:e(`复刻整站…`),description:e(i?`录下每个请求，在这台电脑上回放`:`要 Captae 开着`),icon:B,divider:!0,disabled:!i,onSelect:()=>a(`ctx-clone`)},...o?[{label:e(`用 AI 复刻成可改的工程…`),description:e(i?`经 magpie 重写成 HTML / CSS`:`要 Captae 开着`),icon:M,disabled:!i,onSelect:()=>{j({t:`ai-open`}).catch(()=>void 0),l()}}]:[]],trigger:({triggerProps:t})=>(0,K.jsx)(I,{size:`sm`,variant:`secondary`,icon:(0,K.jsx)(w,{icon:z,size:14}),...t,children:e(`存下`)})})]})}function dt(){typeof chrome<`u`&&chrome.runtime?.id&&chrome.tabs.create({url:`chrome://extensions/?id=${chrome.runtime.id}`}).catch(()=>void 0)}function ft({conn:t,onGear:n,onOpen:r,loading:i,children:a,label:o,foot:s}){let c=o??(t===`ok`?e(`已连上`):t===`off`?e(`没有打开`):t===`nohost`?e(`没有安装`):t===`broken`?e(`连不上`):``);return(0,K.jsxs)(`div`,{className:`xp`,"data-conn":t??void 0,children:[(0,K.jsxs)(`header`,{className:`xp-head`,children:[(0,K.jsx)(E,{size:20}),(0,K.jsx)(`b`,{children:`Captae`}),(0,K.jsxs)(`span`,{className:`st`,children:[i?(0,K.jsx)(L,{size:12,label:e(`正在连接 Captae`)}):t&&(0,K.jsx)(`span`,{className:`cp-live`,"data-off":t!==`ok`||void 0,"data-tone":t===`ok`?void 0:`warn`}),c,t===`ok`&&(0,K.jsx)(D,{content:e(`在 Captae 里打开「浏览器插件」页`),side:`bottom`,align:`end`,children:(0,K.jsx)(p,{icon:W,label:e(`插件设置`),title:``,size:`sm`,onClick:n})})]})]}),a,s===null?null:s?(0,K.jsx)(`footer`,{className:`xp-foot`,children:s}):(0,K.jsxs)(`footer`,{className:`xp-foot`,children:[(0,K.jsx)(`span`,{children:e(`下载的东西都在 Captae 里`)}),r&&t===`ok`&&(0,K.jsxs)(`button`,{type:`button`,className:`xp-link`,onClick:r,children:[e(`打开 Captae`),(0,K.jsx)(w,{icon:N,size:13})]})]})]})}function pt({conn:t,reason:n,waking:r,onWake:i,onRetry:a}){if(t===`off`)return(0,K.jsx)(m,{className:`xp-off`,bare:!0,icon:(0,K.jsx)(E,{size:36}),title:e(`Captae 没有打开`),text:e(r===`fail`?at:`下载都由电脑上的 Captae 完成，打开它就能用。`),action:(0,K.jsx)(I,{size:`sm`,loading:r===`busy`,onClick:i,children:e(r===`busy`?`正在打开…`:r===`fail`?`再试一次`:`打开 Captae`)})});let o=t===`broken`;return(0,K.jsxs)(`div`,{className:`xp-off`,children:[(0,K.jsx)(m,{bare:!0,icon:(0,K.jsx)(E,{size:36}),title:e(o?`连不上 Captae`:`电脑上还没有 Captae`),text:e(o?n===`forbidden`?`Captae 没认出这个插件（插件的身份对不上）。`:`Captae 的连接程序没能启动，可能被移动或删掉了。`:`下载都由电脑上的 Captae 完成，装好就能用。`),action:(0,K.jsxs)(K.Fragment,{children:[!o&&(0,K.jsx)(I,{size:`sm`,variant:`secondary`,onClick:()=>window.open(st,`_blank`,`noopener`),children:e(`下载 Captae`)}),(0,K.jsx)(I,{size:`sm`,variant:`secondary`,icon:(0,K.jsx)(w,{icon:F,size:14}),onClick:a,children:e(`再检查一次`)})]})}),(0,K.jsx)(`ol`,{className:`xp-steps`,children:o?(0,K.jsxs)(K.Fragment,{children:[(0,K.jsx)(`li`,{children:e(ot)}),(0,K.jsx)(`li`,{children:e(`到 Captae 的「浏览器插件」页，点「修复」。`)}),(0,K.jsx)(`li`,{children:e(`回到这里点「再检查一次」。`)})]}):(0,K.jsxs)(K.Fragment,{children:[(0,K.jsx)(`li`,{children:e(ct)}),(0,K.jsx)(`li`,{children:e(`打开一次 Captae，它会自己连上这个浏览器。`)}),(0,K.jsx)(`li`,{children:e(`已经装了还连不上：到 Captae 的「浏览器插件」页点「修复」。`)})]})})]})}function mt(t,n,r){let i=t?.message||n;return r&&(t?.code===`need_login`||t?.code===`need_verify`)?e(`{msg}（下面「带上这个网站的登录状态」关着）`,{msg:i}):i}function ht({it:t,view:n,err:r,loginOff:i,canAI:a=!0,qual:o,qpref:s,onDownload:c,onRetry:l,onStop:u,onSave:d,onPick:f,onAI:m,onOpen:h}){let g=Me(t),v=Pe(t,g,o,s),b=v>=0?g[v]:null,S=Le(t),[C,T]=(0,G.useState)(!1),E=n.k===`rec`;(0,G.useEffect)(()=>{E||T(!1)},[E]);let O,k;switch(n.k){case`rec`:{let r=n.job.got>0?y(n.job.got):``;O=C?(0,K.jsx)(`span`,{className:`bad`,children:r?e(`取消这次录制？已经录的{size}会被删掉。想留下录到的部分，点「停止并保存」。`,{size:r}):e(`取消这次录制？已经录到的会被删掉。想留下录到的部分，点「停止并保存」。`)}):(0,K.jsxs)(`span`,{className:`num`,children:[(0,K.jsx)(`span`,{className:`cp-rec-dot`,"aria-hidden":!0}),_(`正在录制 · 已录 {time}`,{time:(0,K.jsx)(x,{from:n.job.rec.since,asClock:!0})}),r&&` · ${r}`]}),k=C?(0,K.jsxs)(K.Fragment,{children:[(0,K.jsx)(I,{variant:`ghost`,size:`sm`,onClick:()=>T(!1),autoFocus:!0,children:e(`继续录`)}),(0,K.jsx)(I,{variant:`secondary`,size:`sm`,onClick:()=>d(t),children:e(`停止并保存`)}),(0,K.jsx)(I,{variant:`destructive`,size:`sm`,onClick:()=>u(t),children:e(`取消录制`)})]}):(0,K.jsxs)(K.Fragment,{children:[(0,K.jsx)(I,{variant:`ghost`,size:`sm`,onClick:()=>T(!0),children:e(`取消录制`)}),(0,K.jsx)(I,{size:`sm`,icon:(0,K.jsx)(w,{icon:P,size:14}),onClick:()=>d(t),children:e(`停止并保存`)})]});break}case`saving`:O=(0,K.jsxs)(`span`,{className:`num`,children:[n.job.rec?.interrupted?e(`正在整理上次录到的部分`):e(`正在保存录到的部分`),n.job.got>0?` · ${y(n.job.got)}`:``]}),k=(0,K.jsx)(L,{size:14,label:e(`正在保存录到的部分`)});break;case`run`:O=(0,K.jsx)(`span`,{className:`num`,children:`${e(ke[t.kind])} · ${n.text}`}),k=(0,K.jsx)(D,{content:e(`停止下载`),side:`left`,children:(0,K.jsx)(`button`,{type:`button`,className:`xp-ring`,"aria-label":e(`{status}，点一下停止`,{status:n.text}),onClick:()=>u(t),children:(0,K.jsx)(yt,{p:n.p,busy:n.busy})})});break;case`done`:case`got`:O=(0,K.jsxs)(`span`,{children:[S.join(` · `),` · `,(0,K.jsx)(`span`,{className:`ok`,children:n.k===`done`&&n.job.rec?e(`录好了`):e(`下载过了`)})]}),k=(0,K.jsx)(p,{icon:R,label:n.k===`done`&&n.job.rec?e(`录好了，在 Captae 里打开`):e(`下载过了，在 Captae 里打开`),size:`sm`,className:`xp-got`,onClick:()=>h(n.k===`got`?{asset:n.check.assetId,srv:!!n.check.srv}:n.job.assetId==null?{page:`library`,srv:!!n.job.srv}:{asset:n.job.assetId,srv:!!n.job.srv})});break;case`failed`:O=(0,K.jsx)(`span`,{className:`bad`,children:mt(n.job.fail,n.job.err||e(`没下载成功`),i)}),k=(0,K.jsx)(p,{icon:F,label:e(`再试一次`),variant:`secondary`,size:`sm`,onClick:()=>l(t)});break;case`choose`:O=(0,K.jsx)(`span`,{children:(n.job.entries||[]).length?e(`{n}个视频，在 Captae 里选`,{n:n.job.entries.length}):e(`播放列表，在 Captae 里选`)}),k=(0,K.jsx)(p,{icon:U,label:e(`在 Captae 里选要下的`),variant:`secondary`,size:`sm`,onClick:()=>h({page:`downloads`,job:n.job.id})});break;default:{let n=b?.size||X(t),i=g.length>1&&!!b;O=(0,K.jsxs)(K.Fragment,{children:[(0,K.jsx)(`span`,{children:S.join(` · `)+(!i&&n?` · `+n:``)}),i?(0,K.jsx)(de,{align:`start`,title:e(`清晰度`),width:200,items:g.map((n,r)=>({label:n.label,description:[n.size,n.rec?e(`推荐`):``].filter(Boolean).join(` · `)||void 0,checked:r===v,onSelect:()=>f(t,n)})),trigger:({triggerProps:n})=>(0,K.jsxs)(`button`,{type:`button`,className:`xp-q`,"aria-label":e(`{name} 的清晰度：{quality}`,{name:t.name,quality:b.label}),...n,children:[b.label,(0,K.jsx)(w,{icon:te,size:11})]})}):null,i&&n&&(0,K.jsx)(`span`,{className:`num`,children:n})]}),r&&(O=(0,K.jsx)(`span`,{className:`bad`,children:r})),k=(0,K.jsxs)(K.Fragment,{children:[t.kind===`video`&&a&&(0,K.jsx)(D,{content:e(`发给 AI`),side:`left`,children:(0,K.jsx)(p,{icon:M,label:e(`把「{name}」发给 AI`,{name:t.name}),title:``,size:`sm`,className:`xp-ai`,onClick:()=>m(t)})}),(0,K.jsx)(D,{content:e(`下载`),side:`left`,children:(0,K.jsx)(p,{icon:re,label:e(`下载「{name}」`,{name:t.name}),title:``,variant:`secondary`,size:`sm`,onClick:()=>c(t)})})]})}}return(0,K.jsxs)(`li`,{className:`xp-row`,"data-v":n.k,"data-ask":C||void 0,children:[(0,K.jsx)(vt,{it:t}),(0,K.jsxs)(`div`,{className:`body`,children:[(0,K.jsx)(`strong`,{title:t.name,children:t.name}),(0,K.jsx)(`div`,{className:`m`,children:O})]}),(0,K.jsx)(`div`,{className:`act`,children:k})]})}function gt({n:t,on:n,onToggle:r}){return(0,K.jsxs)(`div`,{className:`xp-small`,children:[(0,K.jsx)(`span`,{children:e(n?`列出了{n}张小图片`:`还有{n}张小图片没列出来`,{n:t})}),(0,K.jsx)(`button`,{type:`button`,className:`xp-link`,"aria-pressed":n,onClick:r,children:e(n?`收起`:`显示`)})]})}var _t={video:le,audio:se,image:V};function vt({it:e}){let t=e.kind===`image`?e.url:e.img||e.probe?.thumbnail||``,n=(0,G.useRef)(null),[r,i]=(0,G.useState)(``),[a,o]=(0,G.useState)(!1);return(0,G.useLayoutEffect)(()=>{o(!1),i(n.current?.complete&&n.current.naturalWidth?`now`:``)},[t]),(0,K.jsxs)(`span`,{className:`xp-th`,"data-kind":e.kind,children:[(0,K.jsx)(w,{icon:_t[e.kind],size:16}),t&&!a&&(0,K.jsx)(`img`,{ref:n,src:t,alt:``,loading:`lazy`,referrerPolicy:`no-referrer`,"data-ok":r||void 0,onLoad:t=>{i(e=>e||`fade`);let n=t.currentTarget;e.kind===`image`&&!e.dims&&n.naturalWidth&&j({t:`dims`,itemId:e.id,dims:[n.naturalWidth,n.naturalHeight]}).catch(()=>void 0)},onError:()=>o(!0)})]})}function yt({p:e,busy:t}){return(0,K.jsxs)(`svg`,{width:`18`,height:`18`,viewBox:`0 0 16 16`,"aria-hidden":!0,className:`xp-ringsvg`,children:[(0,K.jsx)(`circle`,{cx:`8`,cy:`8`,r:`6`,fill:`none`,stroke:`var(--ring-track)`,strokeWidth:`2`}),t?(0,K.jsx)(`circle`,{className:`cp-pulse`,cx:`8`,cy:`8`,r:`2.5`,fill:`var(--ink-3)`}):(0,K.jsx)(`circle`,{cx:`8`,cy:`8`,r:`6`,fill:`none`,stroke:`var(--accent)`,strokeWidth:`2`,pathLength:100,strokeDasharray:`${Math.max(0,Math.min(1,e))*100} 100`,strokeLinecap:`round`,transform:`rotate(-90 8 8)`}),(0,K.jsx)(`rect`,{className:`sq`,x:`5.6`,y:`5.6`,width:`4.8`,height:`4.8`,rx:`1`,fill:`var(--ink)`})]})}v(Object.assign({"../i18n/locales/de/common.json":()=>s(()=>import(`./i18n/de-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/de/popup.json":()=>s(()=>import(`./i18n/de-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/en/common.json":()=>s(()=>import(`./i18n/en-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/en/popup.json":()=>s(()=>import(`./i18n/en-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/es/common.json":()=>s(()=>import(`./i18n/es-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/es/popup.json":()=>s(()=>import(`./i18n/es-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/fr/common.json":()=>s(()=>import(`./i18n/fr-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/fr/popup.json":()=>s(()=>import(`./i18n/fr-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ja/common.json":()=>s(()=>import(`./i18n/ja-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ja/popup.json":()=>s(()=>import(`./i18n/ja-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ko/common.json":()=>s(()=>import(`./i18n/ko-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/ko/popup.json":()=>s(()=>import(`./i18n/ko-popup.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/zh-TW/common.json":()=>s(()=>import(`./i18n/zh-TW-common.js`).then(e=>e.default),[],import.meta.url),"../i18n/locales/zh-TW/popup.json":()=>s(()=>import(`./i18n/zh-TW-popup.js`).then(e=>e.default),[],import.meta.url)}));async function bt(){let e=O?await j({t:`lang`}).catch(()=>null):new URLSearchParams(location.search).get(`lang`)||`zh-CN`;await n(a(e)??a(navigator.language)??`en`)}t(O?`system`:k()),d().then(bt).catch(e=>console.error(e)).finally(()=>(0,ue.createRoot)(document.getElementById(`root`)).render((0,K.jsx)(G.StrictMode,{children:(0,K.jsx)(lt,{})})));