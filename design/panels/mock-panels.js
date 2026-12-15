// Panels round mock kit. The scene is today's window (sidebar, AgentView, thread_inspector,
// diff_panel and Workspaces' tabs) with t3code's and Zed's named pieces beside it. Every
// builder returns an HTML string and uses only board/mock.js plus this file.

Object.assign(ICONS, {
  'panel-right': '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>',
  'file-diff': '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M9 10h6"/><path d="M12 7v6"/><path d="M9 17h6"/>',
  subagent: '<circle cx="8" cy="8" r="3"/><circle cx="16" cy="16" r="3"/><path d="M8 11v2a3 3 0 0 0 3 3h2"/>',
  commit: '<circle cx="12" cy="12" r="3"/><line x1="12" x2="12" y1="3" y2="9"/><line x1="12" x2="12" y1="15" y2="21"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  cpu: '<rect width="16" height="16" x="4" y="4" rx="2"/><rect width="6" height="6" x="9" y="9" rx="1"/><path d="M15 2v2"/><path d="M15 20v2"/><path d="M2 15h2"/><path d="M2 9h2"/><path d="M20 15h2"/><path d="M20 9h2"/><path d="M9 2v2"/><path d="M9 20v2"/>',
  lock: '<rect width="18" height="11" x="3" y="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  pin: '<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>',
  'pin-off': '<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/><path d="m2 2 20 20"/>',
  'chev-left': '<path d="m15 18-6-6 6-6"/>',
  'arrow-up': '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
  paperclip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
  layout: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/><path d="M9 21V9"/>',
  rows2: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 12h18"/>',
  expand: '<path d="m21 3-6 6"/><path d="M15 3h6v6"/><path d="m3 21 6-6"/><path d="M9 21H3v-6"/>',
  quote: '<path d="M3 21c3 0 7-1 7-8V5c0-1.25-.756-2.017-2-2H4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1.031V20c0 1 0 1 1 1z"/><path d="M15 21c3 0 7-1 7-8V5c0-1.25-.757-2.017-2-2h-4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2h.75c0 2.25.25 4-2.75 4v3c0 1 0 1 1 1z"/>',
  case: '<path d="M4 20h3l6-14h3"/><path d="m7.5 14 7 .01"/>',
  'text-search': '<path d="M21 6H3"/><path d="M21 12H9"/><path d="M21 18H7"/><circle cx="17" cy="17" r="3"/><path d="m21 21-1.5-1.5"/>',
  'grip-v': '<circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/>',
});

const PN_HAIR = 'rgba(70,75,87,.65)';
const pnEsc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const pnOpen = `<span class="pn-openlink">Open ${ic('external', 'xs')}</span>`;

// The demo world, shared by every option.
const PN_THREADS = [
  { project: 'storefront', mono: 'ST', color: 'g', title: 'Checkout page with pay button', machine: 'This Mac', state: 'working', agent: 'claude', subs: 2 },
  { project: 'storefront', mono: 'ST', color: 'g', title: 'Upgrade Next.js to 15', machine: 'This Mac', state: 'pending', agent: 'codex' },
  { project: 'api', mono: 'AP', color: 't', title: 'Fix flaky login test', machine: 'Devbox 1', state: 'awaiting', agent: 'claude' },
  { project: 'api', mono: 'AP', color: 't', title: 'Rate limiter tests', machine: 'Devbox 1', state: 'done', agent: 'codex' },
  { project: null, mono: null, title: 'Release notes for 0.9', machine: 'This Mac', state: 'idle', agent: 'claude', chat: true },
];
const PN_TABS = [
  { kind: 'changes', title: 'Changes' },
  { kind: 'subthread', title: 'Port the icon picker', state: 'working' },
  { kind: 'file', title: 'pay.ts', git: 'A' },
];

// Zed's file glyphs stand in for the icon theme's one-color 16×16 paths, recolored by CSS.
const PN_FILE_ICONS = {
  "folder": "<path d=\"M4.41707 12.4786H6.20854H11.5829C12.5724 12.4786 13.3744 11.6766 13.3744 10.6872V7.55212V7.10426C13.3744 6.11486 12.5724 5.3128 11.5829 5.3128H9.63778C9.16265 5.3128 8.70699 5.12406 8.37102 4.78808L7.62898 4.04604C7.29301 3.71007 6.83735 3.52133 6.36222 3.52133H4.41707C3.42768 3.52133 2.62561 4.3234 2.62561 5.3128V10.6872C2.62561 11.6766 3.42768 12.4786 4.41707 12.4786Z\" stroke=\"currentColor\" stroke-width=\"1.2\"/>",
  "folder_open": "<path opacity=\"0.8\" d=\"M5.46293 7.92298C5.46938 7.6844 5.66427 7.49307 5.90369 7.49307H13.7073C13.9467 7.49307 14.1401 7.6844 14.1335 7.92298C14.1 9.16418 13.9102 12.4787 12.8403 12.4787H4.50925C5.57932 12.4787 5.4293 9.16418 5.46293 7.92298Z\" fill=\"currentColor\"/><path d=\"M5.46293 7.92298C5.46938 7.6844 5.66427 7.49307 5.90369 7.49307H13.7073C13.9467 7.49307 14.1401 7.6844 14.1335 7.92298C14.1 9.16418 13.9102 12.4787 12.8403 12.4787H4.50925C5.57932 12.4787 5.4293 9.16418 5.46293 7.92298Z\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linejoin=\"round\"/><path d=\"M6.0299 12.481H4.0299C2.92533 12.481 2.0299 11.5856 2.0299 10.481L2 5C2 3.89543 2.89543 3 4 3H5.12223C5.65267 3 6.16137 3.21071 6.53645 3.58579L7.36487 4.41421C7.73995 4.78929 8.24865 5 8.77909 5H10.9507C12.0553 5 12.9507 5.89543 12.9507 7V7.5\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/>",
  "file": "<path d=\"M3 5H11\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/><path d=\"M3 8H13\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/><path d=\"M3 11H9\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/>",
  "typescript": "<path fill-rule=\"evenodd\" clip-rule=\"evenodd\" d=\"M4 2C2.89543 2 2 2.89543 2 4V12C2 13.1046 2.89543 14 4 14H12C13.1046 14 14 13.1046 14 12V4C14 2.89543 13.1046 2 12 2H4ZM11.5104 8.67022C11.4887 8.45185 11.3958 8.28222 11.2315 8.1613C11.0673 8.04039 10.8444 7.97993 10.5629 7.97993C10.3716 7.97993 10.2101 8.007 10.0784 8.06114C9.94662 8.11348 9.84555 8.18657 9.77517 8.28041C9.70659 8.37425 9.67231 8.48073 9.67231 8.59984C9.6687 8.69909 9.68945 8.78572 9.73457 8.85971C9.78149 8.9337 9.84555 8.99777 9.92676 9.05191C10.008 9.10424 10.1018 9.15026 10.2083 9.18996C10.3148 9.22786 10.4285 9.26035 10.5494 9.28742L11.0475 9.40652C11.2893 9.46066 11.5113 9.53285 11.7134 9.62308C11.9155 9.71332 12.0906 9.8243 12.2385 9.95604C12.3865 10.0878 12.5011 10.243 12.5823 10.4216C12.6653 10.6003 12.7078 10.8051 12.7096 11.0361C12.7078 11.3754 12.6211 11.6696 12.4497 11.9186C12.2801 12.1659 12.0346 12.3581 11.7134 12.4952C11.394 12.6306 11.0087 12.6982 10.5575 12.6982C10.1099 12.6982 9.72013 12.6297 9.38807 12.4925C9.05782 12.3553 8.79975 12.1523 8.61387 11.8834C8.42979 11.6127 8.33324 11.278 8.32422 10.8791H9.45845C9.47109 11.065 9.52432 11.2202 9.61817 11.3447C9.71381 11.4675 9.84104 11.5604 9.99985 11.6236C10.1605 11.6849 10.3418 11.7156 10.544 11.7156C10.7425 11.7156 10.9148 11.6867 11.061 11.629C11.209 11.5712 11.3236 11.4909 11.4048 11.388C11.486 11.2852 11.5266 11.167 11.5266 11.0334C11.5266 10.9089 11.4896 10.8042 11.4156 10.7194C11.3434 10.6346 11.237 10.5624 11.0962 10.5029C10.9572 10.4433 10.7867 10.3892 10.5846 10.3404L9.9809 10.1888C9.5135 10.0752 9.14444 9.89739 8.87374 9.65557C8.60304 9.41374 8.46859 9.088 8.4704 8.67834C8.46859 8.34267 8.55792 8.04941 8.73839 7.79857C8.92066 7.54772 9.17061 7.35191 9.48823 7.21115C9.80585 7.07038 10.1668 7 10.571 7C10.9825 7 11.3416 7.07038 11.6484 7.21115C11.957 7.35191 12.197 7.54772 12.3685 7.79857C12.5399 8.04941 12.6284 8.33996 12.6338 8.67022H11.5104ZM3.19995 8.04223V7.07583H7.75313V8.04223H6.05584V12.6198H4.89724V8.04223H3.19995Z\" fill=\"currentColor\"/>",
  "react": "<path d=\"M7.99752 9.14577C8.62961 9.14577 9.14201 8.63336 9.14201 8.00127C9.14201 7.36919 8.62961 6.85678 7.99752 6.85678C7.36543 6.85678 6.85303 7.36919 6.85303 8.00127C6.85303 8.63336 7.36543 9.14577 7.99752 9.14577Z\" fill=\"currentColor\"/><path fill-rule=\"evenodd\" clip-rule=\"evenodd\" d=\"M5.37507 12.5467C5.35849 12.5371 5.26876 12.4764 5.21215 12.1996C5.15576 11.924 5.15423 11.5219 5.24075 11.0018C5.25336 10.926 5.2677 10.8485 5.28376 10.7695C5.61535 10.8289 5.96088 10.8775 6.31735 10.9146C6.52765 11.2048 6.74254 11.4797 6.9598 11.7371C6.8994 11.7906 6.83947 11.8417 6.7801 11.8906C6.37292 12.2255 6.02397 12.4252 5.75706 12.5142C5.48905 12.6036 5.39166 12.5562 5.37507 12.5467ZM4.63463 8.00002C4.48846 7.67278 4.35781 7.34921 4.24347 7.03232C4.16699 7.05793 4.09271 7.08426 4.0207 7.11126C3.52701 7.29639 3.17959 7.49875 2.96906 7.6854C2.75767 7.87282 2.75 7.98085 2.75 8C2.75 8.01916 2.75767 8.12719 2.96906 8.31461C3.17959 8.50126 3.52701 8.70361 4.0207 8.88875C4.09271 8.91575 4.167 8.94208 4.24348 8.96769C4.35782 8.65081 4.48846 8.32725 4.63463 8.00002ZM3.49402 5.70677C3.6016 5.66643 3.71247 5.6276 3.82645 5.59035C3.80173 5.47305 3.77992 5.35765 3.76108 5.24434C3.65732 4.62055 3.63633 4.01923 3.74257 3.49981C3.84858 2.98153 4.10358 2.45543 4.62507 2.15435C5.14656 1.85326 5.72968 1.89548 6.23152 2.06281C6.73448 2.23051 7.24474 2.54935 7.73308 2.95111C7.82179 3.02409 7.91084 3.10068 8.00007 3.18075C8.0893 3.10068 8.17835 3.02409 8.26706 2.9511C8.7554 2.54935 9.26566 2.23051 9.76862 2.06281C10.2705 1.89548 10.8536 1.85326 11.3751 2.15435C11.8966 2.45543 12.1516 2.98153 12.2576 3.49981C12.3638 4.01923 12.3428 4.62055 12.2391 5.24434C12.2202 5.35766 12.1984 5.47308 12.1737 5.59039C12.2876 5.62763 12.3984 5.66644 12.506 5.70677C13.0981 5.9288 13.6293 6.21129 14.026 6.56301C14.4219 6.91396 14.75 7.39783 14.75 8C14.75 8.60218 14.4219 9.08605 14.026 9.437C13.6293 9.78872 13.0981 10.0712 12.506 10.2932C12.3984 10.3336 12.2876 10.3724 12.1737 10.4096C12.1984 10.5269 12.2202 10.6424 12.2391 10.7557C12.3428 11.3795 12.3638 11.9808 12.2576 12.5002C12.1516 13.0185 11.8966 13.5446 11.3751 13.8457C10.8536 14.1468 10.2705 14.1046 9.76862 13.9372C9.26566 13.7695 8.7554 13.4507 8.26706 13.0489C8.17835 12.976 8.08931 12.8994 8.00007 12.8193C7.91084 12.8994 7.82179 12.976 7.73308 13.0489C7.24474 13.4507 6.73448 13.7695 6.23152 13.9372C5.72968 14.1046 5.14657 14.1468 4.62507 13.8457C4.10358 13.5446 3.84859 13.0185 3.74257 12.5002C3.63633 11.9808 3.65732 11.3795 3.76108 10.7557C3.77993 10.6424 3.80174 10.527 3.82646 10.4097C3.71248 10.3724 3.6016 10.3336 3.49402 10.2932C2.90192 10.0712 2.37066 9.78872 1.97395 9.437C1.57812 9.08605 1.25 8.60218 1.25 8C1.25 7.39783 1.57812 6.91396 1.97395 6.56301C2.37066 6.21129 2.90192 5.9288 3.49402 5.70677ZM9.22005 11.8906C9.16067 11.8417 9.10075 11.7906 9.04034 11.7371C9.25761 11.4797 9.4725 11.2048 9.68281 10.9145C10.0393 10.8775 10.3848 10.8289 10.7164 10.7695C10.7324 10.8485 10.7468 10.926 10.7594 11.0018C10.8459 11.5219 10.8444 11.924 10.788 12.1996C10.7314 12.4764 10.6417 12.5371 10.6251 12.5467C10.6085 12.5562 10.5111 12.6036 10.2431 12.5142C9.97617 12.4252 9.62722 12.2255 9.22005 11.8906ZM6.31737 5.08544C6.52766 4.79525 6.74254 4.52034 6.9598 4.26289C6.89939 4.20948 6.83947 4.15832 6.7801 4.10948C6.37292 3.77449 6.02397 3.57479 5.75706 3.4858C5.48905 3.39644 5.39165 3.44381 5.37507 3.45339C5.35849 3.46296 5.26876 3.52362 5.21214 3.80041C5.15576 4.07605 5.15423 4.4781 5.24075 4.99822C5.25336 5.07405 5.2677 5.15152 5.28375 5.23053C5.61535 5.1711 5.96089 5.12247 6.31737 5.08544ZM9.04034 4.26289C9.2576 4.52034 9.47249 4.79526 9.68278 5.08546C10.0393 5.12248 10.3848 5.17112 10.7164 5.23055C10.7324 5.15154 10.7468 5.07406 10.7594 4.99822C10.8459 4.4781 10.8444 4.07605 10.788 3.80041C10.7314 3.52362 10.6417 3.46296 10.6251 3.45339C10.6085 3.44381 10.5111 3.39644 10.2431 3.4858C9.97617 3.57479 9.62722 3.77449 9.22005 4.10947C9.16067 4.15832 9.10074 4.20948 9.04034 4.26289ZM11.3655 8.00002C11.5117 8.32723 11.6423 8.65078 11.7566 8.96765C11.8331 8.94205 11.9073 8.91574 11.9793 8.88875C12.473 8.70361 12.8204 8.50126 13.0309 8.31461C13.2423 8.12719 13.25 8.01916 13.25 8C13.25 7.98085 13.2423 7.87282 13.0309 7.6854C12.8204 7.49875 12.473 7.29639 11.9793 7.11126C11.9073 7.08427 11.8331 7.05796 11.7567 7.03237C11.6423 7.34924 11.5117 7.6728 11.3655 8.00002ZM7.99752 10.1458C9.18189 10.1458 10.142 9.18565 10.142 8.00127C10.142 6.8169 9.18189 5.85678 7.99752 5.85678C6.81315 5.85678 5.85303 6.8169 5.85303 8.00127C5.85303 9.18564 6.81315 10.1458 7.99752 10.1458Z\" fill=\"currentColor\"/>",
  "json": "<path d=\"M5.78125 3C3.90625 3 3.90625 4.5 3.90625 5.5C3.90625 6.5 3.40625 7.50106 2.40625 8C3.40625 8.50106 3.90625 9.5 3.90625 10.5C3.90625 11.5 3.90625 13 5.78125 13\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/><path d=\"M10.2422 3C12.1172 3 12.1172 4.5 12.1172 5.5C12.1172 6.5 12.6172 7.50106 13.6172 8C12.6172 8.50106 12.1172 9.5 12.1172 10.5C12.1172 11.5 12.1172 13 10.2422 13\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
  "book": "<path d=\"M13 11V11.8374C13 11.9431 12.9665 12.046 12.9044 12.1315L12.1498 13.1691C12.0557 13.2985 11.9054 13.375 11.7454 13.375H4.25461C4.09464 13.375 3.94433 13.2985 3.85024 13.1691L3.09563 12.1315C3.03348 12.046 3 11.9431 3 11.8374V3\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/><path d=\"M3 13V11L8 12H13V13H3Z\" fill=\"currentColor\"/><path d=\"M6.63246 3.04418C7.44914 3.31641 8 4.08069 8 4.94155V11.7306C8 12.0924 7.62757 12.3345 7.29693 12.1875L3.79693 10.632C3.61637 10.5518 3.5 10.3727 3.5 10.1751V2.69374C3.5 2.35246 3.83435 2.11148 4.15811 2.2194L6.63246 3.04418Z\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/><path d=\"M9.5 3C8.67157 3 8 3.67157 8 4.5V13C8 12.1954 11.2366 12.0382 12.5017 12.0075C12.7778 12.0008 13 11.7761 13 11.5V3.5C13 3.22386 12.7761 3 12.5 3H9.5Z\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
  "image": "<path d=\"M7.5 4C7.91421 4 8.25 3.66421 8.25 3.25C8.25 2.83579 7.91421 2.5 7.5 2.5C7.08579 2.5 6.75 2.83579 6.75 3.25C6.75 3.66421 7.08579 4 7.5 4Z\" fill=\"currentColor\" stroke=\"currentColor\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/><path d=\"M8 8L10 6L12 8H8Z\" fill=\"currentColor\"/><path d=\"M3 11L6 8L8.375 10.375\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/><path d=\"M7 9L8.5 7.5L10 6L11.5 7.5L13 9\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/><path d=\"M4.375 3H3.5C3.22386 3 3 3.22386 3 3.5V12.5C3 12.7761 3.22386 13 3.5 13H8.35938M10.6406 3H12.5C12.7761 3 13 3.22386 13 3.5V12.5C13 12.7761 12.7761 13 12.5 13H11.125\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/>",
  "git": "<path d=\"M5 13C6.10457 13 7 12.1046 7 11C7 9.89543 6.10457 9 5 9C3.89543 9 3 9.89543 3 11C3 12.1046 3.89543 13 5 13Z\" stroke=\"currentColor\" stroke-width=\"1.2\"/><path d=\"M11 7C12.1046 7 13 6.10457 13 5C13 3.89543 12.1046 3 11 3C9.89543 3 9 3.89543 9 5C9 6.10457 9.89543 7 11 7Z\" fill=\"currentColor\" stroke=\"currentColor\" stroke-width=\"1.2\"/><path d=\"M4.625 3.625V8.375\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/><path d=\"M11 7C11 9.20914 9.20914 11 7 11\" stroke=\"currentColor\" stroke-width=\"1.2\"/>",
  "lock": "<path d=\"M8 9V11\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\"/><path d=\"M8 10C8.55228 10 9 9.55228 9 9C9 8.44772 8.55228 8 8 8C7.44772 8 7 8.44772 7 9C7 9.55228 7.44772 10 8 10Z\" fill=\"currentColor\"/><path d=\"M11 5.75H5C4.30964 5.75 3.75 6.30964 3.75 7V12C3.75 12.6904 4.30964 13.25 5 13.25H11C11.6904 13.25 12.25 12.6904 12.25 12V7C12.25 6.30964 11.6904 5.75 11 5.75Z\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linejoin=\"round\"/><path d=\"M7.99998 2.79321C6.367 2.79321 5.04321 4.117 5.04321 5.74998H10.9568C10.9568 4.117 9.63296 2.79321 7.99998 2.79321Z\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linejoin=\"round\"/>",
  "css": "<path fill-rule=\"evenodd\" clip-rule=\"evenodd\" d=\"M12.58 2H2.5V12.08C2.5 12.5892 2.70229 13.0776 3.06235 13.4376C3.42242 13.7977 3.91078 14 4.42 14H12.58C13.0892 14 13.5776 13.7977 13.9376 13.4376C14.2977 13.0776 14.5 12.5892 14.5 12.08V3.92C14.5 3.41078 14.2977 2.92242 13.9376 2.56235C13.5776 2.20229 13.0892 2 12.58 2ZM3.358 11.6285C3.34615 12.6668 3.96437 13.2311 4.96636 13.232H4.96621C6.06429 13.2456 6.70951 12.4798 6.63088 11.3867H5.48085C5.4899 11.601 5.47243 11.8974 5.36026 12.0313C5.27992 12.1441 5.16183 12.2005 5.00645 12.2005C4.67402 12.1952 4.50788 11.9534 4.50788 11.4753V9.19488C4.50788 8.94247 4.54407 8.75168 4.61645 8.62283C4.73423 8.38524 5.17961 8.3584 5.34825 8.58663C5.47804 8.71252 5.48974 9.04683 5.48101 9.26757H6.63104C6.66099 8.70582 6.53494 8.10381 6.20079 7.80913C5.65853 7.23521 4.37403 7.26765 3.82039 7.80102C3.51213 8.07495 3.358 8.47525 3.358 9.00159V11.6285ZM7.04116 11.3867C7.01043 12.4573 7.50713 13.2473 8.61739 13.232L8.61723 13.2317C10.1571 13.2967 10.5874 11.592 9.96023 10.4759C9.74995 10.1097 9.16994 9.80702 8.71379 9.62981C8.36155 9.46772 8.21038 9.3086 8.20711 8.92079C8.20711 8.55559 8.35983 8.37291 8.66543 8.37291C8.83688 8.37291 8.95357 8.42939 9.01519 8.54217C9.10317 8.6754 9.12454 9.0409 9.11565 9.26742H10.1612C10.1866 8.71627 10.0554 8.11739 9.75509 7.81303C9.26822 7.22257 7.99791 7.24909 7.5115 7.82504C7.0109 8.29179 6.97783 9.4437 7.3346 9.96848C7.49278 10.205 7.75143 10.409 8.1107 10.5809C8.15897 10.6051 8.21552 10.6314 8.27633 10.6598C8.53247 10.7792 8.86416 10.9338 8.97119 11.1046C9.16073 11.3241 9.13593 11.8913 9.00333 12.0877C8.9336 12.1952 8.81285 12.2489 8.64141 12.2489C8.25703 12.2785 8.09666 11.8534 8.12677 11.3867H7.04116ZM10.5474 11.3867C10.5167 12.4573 11.0134 13.2473 12.1236 13.232L12.1235 13.2317C13.6634 13.2967 14.0936 11.592 13.4665 10.4759C13.2562 10.1097 12.6762 9.80702 12.2201 9.62981C11.8678 9.46772 11.7166 9.3086 11.7134 8.92079C11.7134 8.55559 11.8661 8.37291 12.1717 8.37291C12.3431 8.37291 12.4598 8.42939 12.5214 8.54217C12.6094 8.6754 12.6308 9.0409 12.6219 9.26742H13.6674C13.6928 8.71627 13.5617 8.11739 13.2614 7.81303C12.7745 7.22257 11.5042 7.24909 11.0178 7.82504C10.5172 8.29179 10.4841 9.4437 10.8409 9.96848C10.999 10.205 11.2577 10.409 11.617 10.5809C11.6652 10.6051 11.7218 10.6314 11.7826 10.6598C12.0387 10.7792 12.3704 10.9338 12.4775 11.1046C12.667 11.3241 12.6422 11.8913 12.5096 12.0877C12.4399 12.1952 12.3191 12.2489 12.1477 12.2489C11.7633 12.2785 11.6029 11.8534 11.633 11.3867H10.5474Z\" fill=\"currentColor\"/>",
  "chevron_right": "<path d=\"M6.64062 4.64062L9.89062 8.00125L6.64062 11.375\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
  "chevron_down": "<path d=\"M4.63281 6.66406L7.99344 9.89844L11.3672 6.66406\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
};
function pnFileIcon(name, cls = '') {
  const n = String(name || '').toLowerCase();
  let key = 'file';
  if (n === 'folder_open') key = 'folder_open';
  else if (n.endsWith('/') || n === 'src' || n === 'public' || n === 'node_modules') key = 'folder';
  else if (/\.tsx$/.test(n)) key = 'react';
  else if (/\.ts$/.test(n)) key = 'typescript';
  else if (/\.json$|tsconfig|package/.test(n)) key = 'json';
  else if (/\.md$/.test(n)) key = 'book';
  else if (/\.svg$|\.png$|\.jpg$/.test(n)) key = 'image';
  else if (/gitignore|gitattributes/.test(n)) key = 'git';
  else if (/lock/.test(n)) key = 'lock';
  else if (/\.css$/.test(n)) key = 'css';
  const paths = (PN_FILE_ICONS[key] || PN_FILE_ICONS.file).replace(/<path\b[^>]*>/g, (tag) => {
    tag = tag.replace(/fill="black"/g, 'fill="currentColor"');
    if (/fill-rule="evenodd"/.test(tag) && !/\sfill=/.test(tag)) tag = tag.replace('<path', '<path fill="currentColor"');
    return tag;
  });
  return `<svg class="pn-fi ${cls}" viewBox="0 0 16 16" style="width:14px;height:14px;color:var(--mu)">${paths}</svg>`;
}

// Window and crop frames. pnWindow draws today's title bar (the board's older one says Agents).
function pnWindow(parts, { w = 1680, h = 900, over = '' } = {}) {
  return `<div class="m win" style="width:${w}px;height:${h}px"><div class="titlebar">${lights()}${ic('sidebar', 'sm mu')}<span class="sm" style="color:var(--t)">${ic('list','xs')}</span><span class="sm">All projects</span><span class="mu">${ic('chev-down','xs')}</span><div class="viewtabs"><span class="on">Threads</span><span>Workspaces</span></div><span style="width:18px"></span>${ic('users','sm mu')}</div><div class="body" style="position:relative">${parts}${over}</div></div>`;
}
function pnRow(parts, { w, h, over = '' }) {
  return frame(`<div class="row" style="width:100%;height:100%;align-items:stretch;position:relative">${parts}${over}</div>`, { w, h });
}

// Sidebar thread cards, following sidebar/thread_card.rs and the fresh app screenshots.
function pnThreadCard(t, { active = false, lifted = false, raised = false } = {}) {
  const lead = t.mono ? mono(t.mono, t.color || 'g') : ic('chat', 'sm mu');
  const state = t.state ? pill(t.state) : '';
  const machineIc = ic(t.machine === 'Devbox 1' ? 'server' : 'laptop', 'sm');
  const sub = t.subs ? `<span class="cnt">${ic('bot','xs')}${t.subs}</span>` : '';
  return `<div class="pn-thread-card ${active ? 'on' : ''} ${lifted ? 'lifted' : ''}" ${raised ? 'style="margin:0"' : ''}>
    <div class="pn-card-l1">${lead}<span class="trunc">${t.project || 'Chat'}</span><span class="grow"></span>${state}</div>
    <div class="pn-card-l2"><span class="trunc">${t.title}</span></div>
    <div class="pn-card-l3">${machineIc}<span class="trunc">${t.machine}</span>${sub}<span class="grow"></span>${glyph(t.agent || 'claude','sm')}</div>
  </div>`;
}
function pnSidebar({ w = 290, active = 0, lifted = -1 } = {}) {
  const cards = PN_THREADS.map((t, i) => pnThreadCard(t, { active: i === active, lifted: i === lifted })).join('');
  return `<div class="col none" style="width:${w}px;height:100%;background:var(--panel);border-right:1px solid var(--b)">
    <div class="sb-head">${ic('search','sm')}<span class="grow sm">Search…</span>${ibtn('plus')}</div>
    <div class="grow" style="min-height:0;overflow:hidden;padding:2px 0">${cards}</div>
    <div class="sb-foot">${ic('settings','sm')}<span class="sm">Settings</span><span class="grow"></span>${ic('gauge','sm')}<span class="sm">Usage</span></div>
  </div>`;
}

// The conversation column, as crates/app/src/agent_view/layout.rs composes header, centered
// conversation and composer.
function pnBubble(text) { return `<div class="pn-user">${text}</div>`; }
function pnConversation(kind) {
  if (kind === 'sub') return `<div style="align-self:center" class="chip">Subthread of · Checkout page with pay button</div>
    <div class="pn-user" style="align-self:flex-start;max-width:92%;opacity:.75">Checkout page… <span class="mu">· Port the icon picker from Zed…</span></div>
    <div class="pn-meta">Working for 45s</div><div class="row g2" style="font-size:13px;color:var(--mu)"><span class="spin"></span>Running <code class="mono-font">cargo test -p icons</code></div>
    <div class="pn-md"><p>The icon picker is ported and the first pass of tests is running. I’m checking the grid rows and the empty state before reporting back.</p></div>`;
  if (kind === 'short') return `${pnBubble('Add the checkout page with a pay button')}<div class="pn-md"><p>The checkout page is in place with the cart summary, route and button.</p><p>Next I’ll wire the button and add tests.</p></div>`;
  return `${pnBubble('Add the checkout page with a pay button')}
    <div class="pn-meta">Worked for 29s ${ic('chev-right','xs')}</div>
    <div class="pn-md"><h2>Checkout page</h2><p>The page builds. I split the work into:</p><ul><li>a <b>cart summary</b> component</li><li>the <b>POST /api/orders</b> route</li><li>the pay button</li></ul></div>
    <div class="pn-code">export default function Checkout() {
  const cart = useCart()
  return &lt;CheckoutLayout cart={cart} /&gt;
}</div>
    <div class="pn-subcard"><div class="b5" style="margin-bottom:3px">Started 2 subthreads · 1 running</div>
      <div class="pn-subrow"><span class="spin"></span><span class="grow trunc">Port the icon picker</span><span class="xs mu">running · 45s</span>${pnOpen}</div>
      <div class="pn-subrow"><span class="okc">${ic('check','sm')}</span><span class="grow trunc">Write checkout tests</span><span class="xs mu">2m 30s</span>${pnOpen}</div></div>
    <div class="pn-md"><p>Next I’ll wire the pay button and add end-to-end tests.</p></div>`;
}
function pnComposer(text = 'Message the agent…', compact = false) {
  return `<div class="pn-composer ${compact ? 'small' : ''}"><div class="pn-comp-text">${text}</div><div class="pn-comp-row">${ic('paperclip','sm mu')}<span class="chip">✻ Opus 5.5 · High ${ic('chev-down','xs')}</span><span class="grow"></span><span class="pn-send">${ic('arrow-up','sm')}</span></div></div>`;
}
function pnThread({ title = 'Checkout page with pay button', project = 'storefront', crumbs = null, conv = 'checkout', card = '', shift = false, composer = true, w = null, panelOn = true, dim = false, over = '' } = {}) {
  const width = w == null ? 'flex:1;min-width:0' : `flex:none;width:${w}px`;
  const crumbHtml = crumbs ? `${mono('ST','g')}<span class="mu">${project}</span><span class="mu">/</span><span class="mu trunc" style="max-width:170px">${crumbs[0]}</span><span class="mu">/</span><span class="trunc" style="min-width:0">${crumbs[1]}</span><span class="chip" style="height:18px;font-size:11px">${crumbs[2]}</span>` : `${mono(project === 'api' ? 'AP' : 'ST',project === 'api' ? 't' : 'g')}<span class="mu">${project}</span><span class="mu">/</span><span class="trunc" style="min-width:0">${title}</span>${ic('chev-down','xs mu')}`;
  const lane = shift ? 'padding-right:324px;' : '';
  return `<div class="col" style="${width};height:100%;background:var(--ed);position:relative;min-width:0">
    <div class="pn-header">${crumbHtml}<span class="grow"></span><span class="ibtn ${panelOn ? 'on' : ''}" style="${panelOn ? 'color:var(--ac)' : ''}">${ic('panel-right','sm')}</span><span class="ibtn">${ic('panel-bottom','sm')}</span></div>
    <div class="grow" style="min-height:0;position:relative;overflow:hidden;display:flex;flex-direction:column;${dim ? 'opacity:.45' : ''}">
      <div class="grow" style="min-height:0;overflow:hidden;position:relative;${lane}"><div class="pn-conv-col" style="height:100%">${pnConversation(conv)}${composer ? pnComposer() : ''}</div>${card}</div>
    </div>${over}</div>`;
}

// The panel rows copied forward from thread-panel-3 under pn names.
const pnChev = (down = true) => `<span style="color:var(--ph);display:inline-flex">${ic(down ? 'chev-down' : 'chev-right','xs')}</span>`;
const pnRowItem = (icon, label, end = '', { hover = false, iconHtml = null } = {}) => `<div class="pn-details-row" ${hover ? 'style="background:rgba(220,224,229,.08)"' : ''}>${iconHtml || `<span style="width:16px;display:inline-flex;justify-content:center;color:var(--ph);flex:none">${ic(icon,'sm')}</span>`}<span class="grow trunc">${label}</span>${end}</div>`;
const pnHeading = (text) => `<div class="row" style="height:26px;padding:0 10px;font-size:11px;color:var(--ph)">${text}</div>`;
const pnMeter = (label, frac, value, color = 'var(--ac)') => `<div class="pn-meter"><span style="width:52px;color:var(--mu);flex:none">${label}</span><span class="bar"><i style="width:${Math.max(frac*100,2)}%;background:${color}"></i></span><span style="min-width:82px;text-align:right;flex:none">${value}</span></div>`;
const pnZed = () => `<span style="width:14px;height:14px;border-radius:3px;background:#0751cf;color:#fff;display:inline-grid;place-items:center;font:700 8px -apple-system,sans-serif;flex:none">Z</span>`;

function pnDetails({ files = 'none', tree = '', pin = '', foot = true, lineage = true, hoverSub = false, fill = true } = {}) {
  const filesRow = files === 'row' || files === 'open' ? pnRowItem('folder','Files', ic(files === 'open' ? 'chev-down' : 'chev-right','xs')) : '';
  const openTree = files === 'open' && tree ? `<div style="flex:none;height:288px;max-height:300px;overflow:hidden;border-top:1px solid ${PN_HAIR};position:relative;isolation:isolate;background:var(--panel)"><div style="height:288px;overflow:hidden">${tree}</div><i style="position:absolute;right:2px;top:8px;width:3px;height:70px;border-radius:2px;background:rgba(169,175,188,.25);z-index:4"></i></div>` : '';
  const blockTree = files === 'block' && tree ? `<div class="col grow" style="min-height:0;border-top:1px solid ${PN_HAIR}">${pnHeading('Files')}<div class="grow col" style="min-height:0;overflow:hidden">${tree}</div></div>` : '';
  const lineageHtml = lineage ? `<div class="col ${files === 'block' || fill ? 'grow' : 'none'}" style="min-height:0;overflow:hidden;border-top:1px solid ${PN_HAIR}">${pnHeading('Lineage · 1 running')}
    ${pnRowItem('subagent','Port the icon picker', `${hoverSub ? `<span class="ibtn sm">${ic('split','xs')}</span>` : ''}<span class="xs ph">45s</span>`, { hover: hoverSub, iconHtml: '<span style="width:16px;display:inline-flex;justify-content:center"><span class="spin"></span></span>' })}
    ${pnRowItem('subagent','Write checkout tests','<span class="xs ph">2m</span>', { iconHtml: `<span style="width:16px;display:inline-flex;justify-content:center;color:var(--ok)">${ic('check','sm')}</span>` })}
    ${pnHeading('Chats')}${pnRowItem('chat','Why does pay() return null?','<span class="xs ph">12m</span>')}
  </div>` : '<div class="grow"></div>';
  const footHtml = foot ? `<div class="none" style="border-top:1px solid var(--b);padding:4px 0"><div class="row" style="height:28px;gap:6px;padding:0 10px;font-size:12px;color:var(--mu)">${glyph('claude','sm')}<span class="grow">Max</span></div>${pnMeter('5-hour',.52,'48% left','var(--ok)')}${pnMeter('Weekly',.29,'71% left','var(--ok)')}${pnMeter('CPU',.21,'21%')}${pnMeter('Memory',.86,'6.9 / 8 GB','var(--warn)')}${pnMeter('Disk',.86,'197 / 228 GB')}</div>` : '';
  return `<div class="col ${fill ? 'grow' : 'none'}" style="min-height:0;position:relative">${pin ? `<span class="pn-pin">${ic(pin,'xs')}</span>` : ''}
    <div class="none" style="padding:4px 0">${pnRowItem('laptop','This Mac',ic('folder','sm'))}${pnRowItem('', 'Open in Zed', pnChev(), { iconHtml: `<span style="width:16px;display:inline-flex;justify-content:center">${pnZed()}</span>` })}</div>
    <div class="none" style="padding:4px 0;border-top:1px solid ${PN_HAIR}">${pnRowItem('branch','main',pnChev())}${pnRowItem('commit','Commit',pnChev())}${pnRowItem('file-diff','Changes <span style="color:var(--ph)">vs origin/main</span>','<span class="okc sm">+266</span>&nbsp;<span class="delc sm">−5</span>')}${filesRow}</div>${openTree}${blockTree}${lineageHtml}${footHtml}</div>`;
}
function pnAgent(inner, { w = 280, seg = -1, over = '' } = {}) {
  const segbar = seg >= 0 ? `<div class="row" style="height:36px;flex:none;border-bottom:1px solid var(--b);justify-content:center">${pnSeg(['Details','Files'],seg)}</div>` : '';
  return `<div class="col none" style="width:${w}px;height:100%;background:var(--panel);border-left:1px solid var(--b);position:relative">${segbar}<div class="col grow" style="min-height:0">${inner}</div>${over}</div>`;
}
function pnDrill(tree, { folder = 'storefront' } = {}) {
  return `<div class="col grow" style="min-height:0"><div class="row" style="height:36px;flex:none;border-bottom:1px solid var(--b);padding:0 8px;gap:6px">${ic('chev-left','sm')}<span class="sm mu">Details</span><span class="grow"></span><span class="sm ph">${folder}</span></div><div class="grow col" style="min-height:0;overflow:hidden">${tree}</div></div>`;
}

// The floating forms of the same details panel (t3code's card and the other card candidates).
function pnCard(kind, { w = 280, pin = '' } = {}) {
  const base = `width:${w}px;background:var(--panel);border:1px solid var(--b);box-shadow:0 12px 32px rgba(0,0,0,.45);overflow:hidden;z-index:15;display:flex;flex-direction:column`;
  const pinHtml = pin ? `<span class="pn-pin">${ic(pin,'xs')}</span>` : '';
  if (kind === 'inset') return `<div style="position:absolute;top:8px;right:8px;bottom:8px;${base};border-radius:12px">${pinHtml}${pnDetails({ foot: true })}</div>`;
  if (kind === 'compact') return `<div style="position:absolute;top:12px;right:12px;${base};border-radius:16px;padding:4px 0">${pinHtml}${pnRowItem('laptop','This Mac <span class="ph">· storefront</span>','')}${pnRowItem('branch','main','')}${pnRowItem('file-diff','Changes','<span class="okc sm">+266</span>&nbsp;<span class="delc sm">−5</span>')}${pnRowItem('subagent','1 subthread running','<span class="spin"></span>')}</div>`;
  if (kind === 'split') {
    const top = `<div style="position:absolute;top:12px;right:12px;${base};border-radius:16px;max-height:55%">${pnDetails({ foot:false, fill:false })}</div>`;
    const bottom = `<div style="position:absolute;right:12px;bottom:12px;${base};border-radius:16px;padding:4px 0"><div class="row" style="height:28px;gap:6px;padding:0 10px;font-size:12px;color:var(--mu)">${glyph('claude','sm')}<span class="grow">Max</span></div>${pnMeter('5-hour',.52,'48% left','var(--ok)')}${pnMeter('Weekly',.29,'71% left','var(--ok)')}${pnMeter('CPU',.21,'21%')}${pnMeter('Memory',.86,'6.9 / 8 GB','var(--warn)')}${pnMeter('Disk',.86,'197 / 228 GB')}</div>`;
    return top + bottom;
  }
  const shadow = kind === 'overlay' ? '0 24px 60px rgba(0,0,0,.6)' : '0 12px 32px rgba(0,0,0,.45)';
  return `<div style="position:absolute;top:12px;right:12px;${base};border-radius:16px;max-height:calc(100% - 24px);box-shadow:${shadow}">${pinHtml}${pnDetails({ foot: true, fill: false })}</div>`;
}

// Tab icons and bars. Workspaces' bar is the default because its 36 px rule aligns with every
// neighboring header.
function pnTabIcon(tab) {
  if (tab.kind === 'changes') return ic('file-diff','sm');
  if (tab.kind === 'subthread') return tab.state === 'working' ? '<span class="spin"></span>' : ic('subagent','sm');
  if (tab.kind === 'chat') return ic('chat','sm');
  if (tab.kind === 'thread') return `${glyph('claude','sm')}${tab.state ? dot(tab.state) : ''}`;
  if (tab.kind === 'file') return pnFileIcon(tab.title);
  if (tab.kind === 'terminal') return ic('terminal','sm');
  if (tab.kind === 'artifact') return ic('globe','sm');
  return ic('file','sm');
}
function pnTab(tab, i, active, bar) {
  const cls = `${i === active ? 'on' : ''} ${tab.sel ? 'sel' : ''} ${tab.preview ? 'preview' : ''}`;
  const pin = tab.pinned || /^📌/.test(tab.title) ? `<span class="pin">${ic('pin','xs')}</span>` : '';
  const title = String(tab.title).replace(/^📌/, '');
  const titleColor = bar === 'zed' && tab.git ? `color:${tab.git === 'A' ? 'var(--ok)' : 'var(--warn)'}` : '';
  const close = tab.dirty ? `<span class="dot working" style="width:6px;height:6px"></span>` : (bar === 'zed' || i === active || bar === 'icons' ? `<span class="x">${ic('x','xs')}</span>` : '');
  const flex = title.length <= 10 ? 'flex:none;min-width:0;max-width:none' : 'flex:0 1 auto;min-width:64px;max-width:170px';
  if (bar === 'icons') {
    if (i !== active) {
      const glyphOnly = tab.kind === 'thread' ? glyph('claude','sm') : pnTabIcon(tab);
      const stateDot = tab.state ? `<span class="dot ${tab.state}" style="position:absolute;right:-2px;top:-2px;width:6px;height:6px"></span>` : '';
      return `<div class="pn-icon-tab" title="${pnEsc(title)}">${glyphOnly}${stateDot}</div>`;
    }
    return `<div class="pn-icon-tab pn-tab on ${cls}" style="${flex}">${pnTabIcon(tab)}<span class="t">${title}</span><span class="x">${ic('x','xs')}</span></div>`;
  }
  if (bar === 'pills') return `<div class="pn-tab pn-pill-tab ${cls}" style="${flex}">${pin}${pnTabIcon(tab)}<span class="t" style="${titleColor}">${title}</span>${close}</div>`;
  if (bar === 'zed') return `<div class="pn-tab pn-zed-tab ${cls}" style="${flex}">${pin}${pnTabIcon(tab)}<span class="t" style="${titleColor}">${title}</span><span class="x">${ic('x','xs')}</span></div>`;
  return `<div class="pn-tab pn-ws-tab ${cls}" style="${flex}">${pin}${pnTabIcon(tab)}<span class="t" style="${titleColor}">${title}</span>${close}</div>`;
}
function pnEndButtons(end, bordered = true, plus = true, close = true, splitDown = false) {
  return `<div class="pn-endbtns ${bordered ? 'bordered' : ''}">${plus ? ibtn('plus') : ''}${ibtn('split')}${splitDown ? ibtn('split-v') : ''}${ibtn('maximize')}${close ? ibtn('x') : ''}</div>`;
}
function pnTabBar(bar, tabs, active, end, bare = false) {
  const height = bar === 'zed' ? 32 : 36;
  const bg = bar === 'pills' ? 'var(--ed)' : 'var(--panel)';
  const pad = bar === 'pills' ? 'padding:0 8px;gap:4px;align-items:center' : '';
  const plus = `<div class="row" style="align-items:center;align-self:center;padding:0 4px">${ibtn('plus')}</div>`;
  return `<div class="pn-tabbar" style="height:${height}px;background:${bg};border-bottom:1px solid var(--b);${pad}">${tabs.map((t,i)=>pnTab(t,i,active,bar)).join('')}${plus}${pnEndButtons(end, bar === 'ws', false, bar !== 'zed', bare)}</div>`;
}
function pnDropOverlay(drop) {
  if (!drop) return '';
  if (drop.zone === 'all') return `<div class="drop" style="inset:0;display:grid;place-items:center"><span class="pn-drop-label">${drop.label || 'Open beside'}</span></div>`;
  if (drop.zone === 'bar') return `<div style="position:absolute;left:0;right:0;top:0;height:36px;background:rgba(116,173,232,.12);z-index:8"><i style="position:absolute;top:0;bottom:0;width:2px;background:var(--ac);left:${96 + (drop.at || 0)*118}px"></i></div>`;
  if (drop.zone === 'grid') {
    const at = drop.at || 'center';
    const style = at === 'right' ? 'left:50%;top:0;width:50%;height:100%' : at === 'left' ? 'left:0;top:0;width:50%;height:100%' : at === 'bottom' ? 'left:0;top:50%;width:100%;height:50%' : at === 'top' ? 'left:0;top:0;width:100%;height:50%' : 'left:33.3%;top:33.3%;width:33.4%;height:33.4%';
    return `<div style="position:absolute;inset:36px 0 0 0;z-index:8;background-image:linear-gradient(rgba(116,173,232,.12) 1px,transparent 1px),linear-gradient(90deg,rgba(116,173,232,.12) 1px,transparent 1px);background-size:33.33% 33.33%;pointer-events:none"><div class="drop" style="${style};display:grid;place-items:center"><span class="pn-drop-label">${drop.label || 'New group'}</span></div></div>`;
  }
  return '';
}
function pnTabs({ w = 520, grow = false, bare = false, bar = 'ws', tabs = PN_TABS, active = 0, body = '', drop = null, sheet = false, focus = false, end = true, over = '' } = {}) {
  const sizing = grow ? 'flex:1;min-width:0' : `flex:none;width:${w}px`;
  const pos = sheet ? 'position:absolute;top:0;right:0;bottom:0;box-shadow:-24px 0 48px rgba(0,0,0,.5);z-index:14' : 'position:relative';
  const focusRing = focus ? '<div style="position:absolute;inset:0;box-shadow:inset 0 0 0 1px var(--bf);z-index:20;pointer-events:none"></div>' : '';
  let content;
  if (bar === 'rail') {
    const railTabs = tabs.map((t,i)=>`<div class="pn-rail-tab ${i===active?'on':''}">${pnTabIcon(t)}</div>`).join('');
    const caption = `<div class="row" style="height:28px;flex:none;border-bottom:1px solid var(--bv);padding:0 8px;gap:6px;color:var(--mu);font-size:12px">${pnTabIcon(tabs[active]||{})}<span class="trunc">${(tabs[active]||{}).title||''}</span></div>`;
    content = `<div class="col grow" style="min-height:0;margin-right:36px">${caption}<div class="pn-fill">${body}</div></div><div class="pn-rail">${railTabs}${ibtn('plus')}<span class="grow"></span>${ibtn('x')}</div>`;
  } else {
    content = `${bar === 'none' ? '' : pnTabBar(bar, tabs, active, end, bare)}<div class="pn-fill">${body}</div>`;
  }
  return `<div class="col" style="${sizing};height:100%;background:var(--ed);${bare ? '' : 'border-left:1px solid var(--b);'}${pos};overflow:hidden">${content}${pnDropOverlay(drop)}${over}${focusRing}</div>`;
}
function pnSplit(dir, ratio, a, b) { return split(dir, ratio, a, b); }

// Bodies shown in tabs. Each is one flex column filling its pane, as the contract requires.
function pnDiffHunk(lines) {
  return `<div style="border-top:1px solid var(--bv)"><div class="pn-diff-line" style="color:var(--ph)"><span class="ln"></span>@@ -0,0 +1,24 @@</div>${lines}</div>`;
}
const pnDiffLine = (n, sign, text, cls) => `<div class="pn-diff-line ${cls}"><span class="ln">${n}</span><span style="flex:none;width:12px;color:${cls === 'add' ? 'var(--ok)' : 'var(--del)'}">${sign}</span><span class="trunc" style="white-space:pre">${text}</span></div>`;
function pnFileHead(path, status, plus, minus, open = true, hunk = '') {
  return `<div class="pn-diff-file"><div class="row" style="height:32px;padding:0 8px;gap:6px;font-size:13px">${ic(open ? 'chev-down' : 'chev-right','xs mu')}<span class="mu trunc">${path}</span><span class="grow"></span><span class="sm ${status === 'Added' ? 'okc' : 'warnc'}">${status}</span><span class="okc sm">+${plus}</span><span class="delc sm">−${minus}</span><span class="chip" style="height:18px;font-size:11px">Viewed</span></div>${hunk}</div>`;
}
function pnChanges() {
  const payLines = [
    pnDiffLine(1,'+',"import type { Cart } from './cart'",'add'), pnDiffLine(2,'+','','add'), pnDiffLine(3,'+','export type PayResult = {','add'), pnDiffLine(4,'+','  id: string','add'), pnDiffLine(5,'+','  status: \'paid\' | \'failed\'','add'), pnDiffLine(6,'+','}','add'), pnDiffLine(7,'+','','add'), pnDiffLine(8,'+','export async function pay(cart: Cart) {','add')].join('');
  const pageLines = [pnDiffLine(31,' ','export default function Checkout() {',''), pnDiffLine(32,'−','  return <CartPage />','del'), pnDiffLine(33,'+','  const cart = useCart()','add'), pnDiffLine(34,'+','  return <CheckoutLayout cart={cart} />','add')].join('');
  return `<div class="pn-fill" style="background:var(--ed)"><div class="row" style="height:32px;flex:none;border-bottom:1px solid var(--b);padding:0 8px;gap:6px;font-size:13px"><span class="b5">Changes vs main</span>${ic('chev-down','xs mu')}<span class="grow"></span><span class="xs mu">0/5 viewed</span>${ibtn('chev-up')}${ibtn('chev-down')}${ibtn('more')}</div><div class="row" style="height:28px;flex:none;padding:0 8px;font-size:12px;color:var(--mu);gap:6px"><span>5 files</span><span class="okc">+266</span><span class="delc">−5</span><span class="grow"></span><span>Against main</span></div><div class="grow" style="min-height:0;overflow:hidden">${pnFileHead('src/lib/pay.ts','Added',24,0,true,pnDiffHunk(payLines))}${pnFileHead('src/app/checkout/page.tsx','Modified',38,3,true,pnDiffHunk(pageLines))}${pnFileHead('src/components/PayButton.tsx','Added',92,1,false)}${pnFileHead('src/components/CartSummary.tsx','Added',86,0,false)}${pnFileHead('package.json','Modified',26,1,false)}</div></div>`;
}

function pnSub({ kind = 'subthread', head = false, composer = true } = {}) {
  const headHtml = head ? `<div class="pn-header" style="background:var(--ed)">${glyph('claude','sm')}<span class="grow trunc">Port the icon picker</span><span class="xs mu">45s</span>${ibtn('expand')}${ibtn('x')}</div>` : '';
  let inner = '';
  if (kind === 'chat') inner = `<div class="pn-conv-col"><div class="pn-messages"><div class="chip" style="align-self:center">Context from · Checkout page with pay button</div>${pnBubble('Why does pay() return null?')}<div class="pn-md"><p><code>pay()</code> returns null when the order endpoint answers with a non-JSON error. The checkout route then treats the payment as unfinished.</p><p>The fix is to parse the error branch explicitly and surface it to the button state.</p></div></div>${composer ? pnComposer('Ask a side question…', true) : ''}</div>`;
  else if (kind === 'thread') inner = `<div class="pn-conv-col"><div class="pn-messages">${pnBubble('Fix the flaky login test')}<div class="pn-md"><p>The login spec fails because the fake clock keeps running after the request completes.</p></div><div class="card" style="border-color:rgba(180,119,207,.55);padding:10px"><div class="b5" style="font-size:13px;margin-bottom:8px">Which test runner should I use?</div><div class="row" style="height:28px;border-top:1px solid var(--bv)">Vitest</div><div class="row" style="height:28px;border-top:1px solid var(--bv)">Jest</div></div></div>${composer ? pnComposer('Message the agent…', true) : ''}<div class="row" style="height:26px;flex:none;color:var(--ph);font-size:12px;border-top:1px solid var(--bv)">Devbox 1 · main</div></div>`;
  else inner = `<div class="pn-conv-col"><div class="pn-messages">${pnConversation('sub')}</div>${composer ? pnComposer('Message the subthread…', true) : ''}</div>`;
  return `<div class="pn-fill" style="background:var(--ed)">${headHtml}<div class="grow" style="min-height:0;overflow:hidden;display:flex;flex-direction:column">${inner}</div></div>`;
}

// A TypeScript buffer as Zed's editor draws it, with the toolbar variants of the viewer topic.
function pnCodeLines() {
  return [
    ["import type { Cart } from './cart'", 'tm'], ['', ''], ['export type PayResult = {', 'tm'], ['  id: string', ''], ["  status: 'paid' | 'failed'", 'tg'], ['}', ''], ['', ''], ['export async function pay(cart: Cart): Promise<PayResult> {', 'tb'], ['  const response = await fetch(\'/api/orders\', {', ''], ['    method: \'POST\',', 'tg'], ["    headers: { 'content-type': 'application/json' },", 'tg'], ['    body: JSON.stringify({', ''], ['      items: cart.items,', ''], ['      total: cart.total,', ''], ['    }),', ''], ['  })', ''], ['', ''], ['  if (!response.ok) {', 'tm'], ['    throw new Error(`Payment failed: ${response.status}`)', 'tr'], ['  }', ''], ['', ''], ['  const order = await response.json()', ''], ['  return {', ''], ['    id: order.id,', ''], ["    status: 'paid',", 'tg'], ['  }', ''], ['}', ''],
  ];
}
function pnFile({ mode = 'ro', path = 'src/lib/pay.ts' } = {}) {
  const parts = path.split('/');
  const crumbs = parts.map((p,i)=>`<span class="${i===parts.length-1?'':'ph'}">${p}</span>`).join('<span class="ph"> › </span>');
  let controls = `<span class="chip" style="height:22px">${ic('lock','xs')} Read-only</span><span class="btn sm">Open in Zed</span>${ibtn('copy')}`;
  if (mode === 'quote') controls = `<span class="chip" style="height:22px">${ic('lock','xs')} Read-only</span><span class="btn sm">Open in Zed</span>${ibtn('copy')}`;
  if (mode === 'review') controls = `${pnSeg(['File','Diff'],0)}<span class="okc sm">+24</span>&nbsp;<span class="delc sm">−3</span>`;
  if (mode === 'unlock') controls = `<span class="chip" style="height:22px;color:var(--ac)">${ic('pencil','xs')} Editing</span><span class="btn sm ghost">Discard</span><span class="btn sm primary">Save ⌘S</span>`;
  if (mode === 'edit') controls = `<span class="btn sm">Open in Zed</span>${ibtn('copy')}`;
  const lines = pnCodeLines();
  const nums = lines.map((_,i)=>`<div>${i+1}</div>`).join('');
  const bodyRows = lines.map(([txt,color],i)=>`<div style="min-height:20px;color:${color ? `var(--${color})` : '#c8ccd4'};${mode === 'quote' && i+1 >= 12 && i+1 <= 16 ? 'background:rgba(116,173,232,.22);margin:0 -12px;padding:0 12px' : ''};${(mode === 'unlock' || mode === 'edit') && i+1 === 14 ? 'background:rgba(255,255,255,.04);margin:0 -12px;padding:0 12px' : ''}">${txt || ' '}${(mode === 'unlock' || mode === 'edit') && i+1 === 14 ? '<span class="cursor" style="width:2px;height:14px"></span>' : ''}</div>`);
  if (mode === 'review') bodyRows.splice(21,0,'<div style="min-height:20px;background:rgba(208,114,119,.12);margin:0 -12px;padding:0 12px;display:flex;align-items:center;color:#e5b1b4">−&nbsp;&nbsp;return null<span style="margin-left:auto"></span><span class="btn sm" style="height:18px">Revert</span><span class="hint" style="margin-left:8px">⌥↓ Next</span></div>');
  const body = bodyRows.join('');
  const quote = mode === 'quote' ? `<div class="pop row" style="left:56px;top:364px;height:26px;align-items:center;padding:0 7px;gap:8px;font-size:12px;z-index:8">${ic('quote','xs')}<span>Add to prompt</span><kbd>⌘L</kbd><span class="ph">|</span><span>Copy</span></div>` : '';
  const warnbar = mode === 'edit' ? `<div class="row" style="height:30px;flex:none;background:rgba(222,193,132,.12);border-bottom:1px solid rgba(222,193,132,.35);padding:0 8px;gap:8px;font-size:12px"><span class="warnc">Claude changed this file while you were editing</span><span class="grow"></span><span class="btn sm">Reload</span><span class="btn sm">Keep mine</span></div>` : '';
  const gutterBars = mode === 'review' ? `<i style="position:absolute;right:0;top:${8+8*20}px;height:${9*20}px;width:3px;background:var(--ok)"></i><i style="position:absolute;right:0;top:${8+21*20}px;height:20px;width:3px;background:var(--warn)"></i>` : '';
  return `<div class="pn-fill" style="background:var(--ed);position:relative"><div class="row" style="height:32px;flex:none;border-bottom:1px solid var(--b);padding:0 8px;gap:8px;font-size:12px">${crumbs}<span class="grow"></span>${controls}</div>${warnbar}<div class="pn-file-code"><div class="pn-gutter">${nums}${gutterBars}</div><div class="pn-codebody">${body}</div></div>${quote}</div>`;
}
function pnTerm() { return `<div class="pn-fill">${term(SCREENS.dev,'flex:1')}</div>`; }
function pnArtifact() {
  return `<div class="pn-fill" style="background:var(--ed)"><div class="row" style="height:32px;flex:none;border-bottom:1px solid var(--b);padding:0 8px;gap:8px;font-size:12px"><span class="b5">Checkout flow · v3</span><span class="grow"></span>${pnSeg(['Desktop','Phone'],0)}</div><div class="grow" style="display:grid;place-items:center;padding:16px"><div style="width:min(420px,90%);height:78%;background:#f4f5f7;border-radius:10px;padding:22px;color:#333"><div style="height:28px;width:55%;border-radius:4px;background:#cfd3d9;margin-bottom:18px"></div><div style="height:8px;border-radius:4px;background:#dde0e5;margin:10px 0"></div><div style="height:8px;width:86%;border-radius:4px;background:#dde0e5;margin:10px 0"></div><div style="height:8px;width:72%;border-radius:4px;background:#dde0e5;margin:10px 0"></div><div style="height:30px;width:120px;border-radius:6px;background:#3478d8;margin-top:22px"></div></div></div></div>`;
}
function pnMiniCard(tab) {
  const lines = Array.from({length:5},(_,i)=>`<div style="height:5px;border-radius:2px;background:rgba(169,175,188,.18);margin:7px 8px 0;width:${88-i*9}%"></div>`).join('');
  return `<div style="width:176px;height:112px;flex:none;border:1px solid var(--b);border-radius:8px;background:var(--ed);overflow:hidden"><div class="row" style="height:22px;border-bottom:1px solid var(--bv);padding:0 6px;gap:5px;font-size:11px;color:var(--mu)">${pnTabIcon(tab)}<span class="grow trunc">${String(tab.title).replace(/^📌/,'')}</span>${tab.state ? dot(tab.state) : ''}</div>${lines}</div>`;
}
function pnStrip(tabs) {
  return `<div class="col none" style="width:200px;border-left:1px solid var(--b);background:var(--panel);padding:12px;gap:10px;overflow:hidden">${tabs.map(pnMiniCard).join('')}</div>`;
}
function pnLayoutPicker({ left, top }) {
  const glyphs = [
    '<rect x="3" y="4" width="38" height="20" rx="2"/>', '<rect x="3" y="4" width="18" height="20" rx="2"/><rect x="23" y="4" width="18" height="20" rx="2"/>', '<rect x="3" y="4" width="38" height="9" rx="2"/><rect x="3" y="15" width="38" height="9" rx="2"/>', '<rect x="3" y="4" width="22" height="20" rx="2"/><rect x="27" y="4" width="14" height="9" rx="2"/><rect x="27" y="15" width="14" height="9" rx="2"/>', '<rect x="3" y="4" width="18" height="9" rx="2"/><rect x="23" y="4" width="18" height="9" rx="2"/><rect x="3" y="15" width="18" height="9" rx="2"/><rect x="23" y="15" width="18" height="9" rx="2"/>'
  ];
  const labels = ['Single','Columns','Rows','Main + side','Grid'];
  return `<div class="pop row" style="left:${left}px;top:${top}px;padding:8px;gap:8px;align-items:flex-start">${glyphs.map((g,i)=>`<div class="col" style="align-items:center;gap:3px"><svg width="44" height="32" viewBox="0 0 44 32" style="stroke:${i===1?'var(--ac)':'var(--mu)'};fill:none;stroke-width:1.4">${g}</svg><span style="font-size:11px;color:${i===1?'var(--t)':'var(--mu)'}">${labels[i]}</span></div>`).join('')}</div>`;
}

// Resize handles, drag cursors, lifted cards and drop ghosts.
function pnHandle(kind, state = 'idle') {
  let inner = '';
  const active = state !== 'idle';
  if (kind === 'edge' && active) inner = `<div class="hit" style="background:rgba(116,173,232,.10)"></div>`;
  if (kind === 'rail') inner = active ? `<div style="position:absolute;top:0;bottom:0;left:${state === 'drag' ? '-1px' : '0'};width:${state === 'drag' ? '2px' : '1px'};background:${state === 'drag' ? 'var(--ac)' : '#6b7280'}"></div>` : '';
  if (kind === 'sash') inner = active ? '<div style="position:absolute;top:0;bottom:0;left:-2px;width:4px;background:var(--ac)"></div>' : '';
  if (kind === 'grip') inner = `<div style="position:absolute;top:calc(50% - 16px);left:-2px;width:4px;height:32px;border-radius:2px;background:${state === 'drag' ? 'var(--ac)' : '#6b7280'}"></div>`;
  if (kind === 'divider') inner = active ? `<div style="position:absolute;top:0;bottom:0;left:${state === 'drag' ? '-1px' : '0'};width:${state === 'drag' ? '2px' : '1px'};background:var(--bf)"></div>` : '';
  const cursor = active ? pnCursor('col',{left:-9,top:'45%'}) : '';
  return `<div class="pn-handle">${inner}${cursor}</div>`;
}
function pnCursor(kind, { left, top }) {
  const pos = `left:${typeof left === 'number' ? left+'px' : left};top:${typeof top === 'number' ? top+'px' : top}`;
  const path = kind === 'col' ? '<path d="M6 4 2 9l4 5M12 4l4 5-4 5M2 9h14" stroke="#111" stroke-width="4" fill="none"/><path d="M6 4 2 9l4 5M12 4l4 5-4 5M2 9h14" stroke="#fff" stroke-width="2" fill="none"/>' : kind === 'grab' ? '<path d="M5 8V4a2 2 0 0 1 4 0v3V3a2 2 0 0 1 4 0v5l1 4-2 4H6L3 9z" fill="#fff" stroke="#111" stroke-width="1.5"/>' : '<path d="M4 2 13 10H9l-2 5z" fill="#fff" stroke="#111" stroke-width="1.2"/>';
  return `<svg class="pn-cursor" style="${pos}" viewBox="0 0 18 18">${path}</svg>`;
}
function pnLifted({ left, top, i = 2, hang = false } = {}) {
  const cursor = hang ? pnCursor('arrow',{left:-12,top:-10}) : pnCursor('arrow',{left:'40%',top:'50%'});
  return `<div class="pn-lifted" style="left:${left}px;top:${top}px">${pnThreadCard(PN_THREADS[i],{raised:true})}${cursor}</div>`;
}
function pnGhost({ left, top, w, h, label, dim = false, vertical = false }) {
  const chip = `<span class="pn-drop-label" style="${dim ? 'background:var(--sel);color:var(--mu);' : ''}${vertical ? 'transform:rotate(90deg);' : ''}">${label}</span>`;
  const style = dim ? `border:1.5px dashed var(--b);background:transparent` : `background:rgba(116,173,232,.22);border:1.5px solid var(--ac)`;
  return `<div style="position:absolute;z-index:12;left:${left}px;top:${top}px;width:${w}px;height:${h}px;border-radius:6px;display:grid;place-items:center;${style}">${chip}</div>`;
}

// storefront's explorer tree, following Zed's project panel rows and git colors.
const PN_TREE_ROWS = [
  { n: '.gitignore', d: 0, icon: 'git' }, { n: 'README.md', d: 0 }, { n: 'package.json', d: 0, st: 'M', plus: 26, minus: 1 }, { n: 'tsconfig.json', d: 0 }, { n: 'public', d: 0, dir: true, open: false }, { n: 'logo.svg', d: 1, hide: true }, { n: 'src', d: 0, dir: true, open: true, changed: true }, { n: 'app', d: 1, dir: true, open: true, changed: true }, { n: 'cart', d: 2, dir: true, open: false }, { n: 'checkout', d: 2, dir: true, open: true, changed: true }, { n: 'page.tsx', d: 3, st: 'M', plus: 38, minus: 3 }, { n: 'layout.tsx', d: 2 }, { n: 'components', d: 1, dir: true, open: false, changed: true, sum: '+178 −1' }, { n: 'CartSummary.tsx', d: 2, st: 'A', hide: true, plus: 86, minus: 0 }, { n: 'PayButton.tsx', d: 2, st: 'A', hide: true, plus: 92, minus: 1 }, { n: 'lib', d: 1, dir: true, open: true, changed: true }, { n: 'cart.ts', d: 2 }, { n: 'pay.ts', d: 2, st: 'A', sel: true, plus: 24, minus: 0 }, { n: 'node_modules', d: 0, dir: true, open: false, ignored: true },
];
function pnTreeRow(r, kind, q = '') {
  const indent = (kind === 'vscode' ? 16 : 20) * r.d;
  const chevron = kind === 'vscode' && r.dir ? `<span style="width:12px;color:var(--ph);display:inline-flex">${ic(r.open ? 'chev-down' : 'chev-right','xs')}</span>` : kind === 'vscode' ? '<span style="width:12px"></span>' : '';
  const icon = r.n === '..' ? pnFileIcon('src/') : r.dir ? pnFileIcon(r.open ? 'folder_open' : r.n + '/') : pnFileIcon(r.n);
  const color = r.ignored ? 'var(--ph)' : r.st === 'A' ? 'var(--ok)' : r.st === 'M' || r.changed ? 'var(--warn)' : 'inherit';
  const end = kind === 'vscode' ? `<span class="gitst" style="color:${r.st === 'A' ? 'var(--ok)' : 'var(--warn)'}">${r.st || (r.changed ? '●' : '')}</span>` : kind === 'counts' && r.st ? `<span class="gitst"><span class="okc">+${r.plus}</span> <span class="delc">−${r.minus}</span></span>` : kind === 'counts' && r.sum ? `<span class="gitst ph">${r.sum}</span>` : '';
  const guides = Array.from({length:r.d},(_,i)=>`<i class="pn-guide" style="left:${(kind === 'vscode' ? 16 : 20)*(i+1)-7}px"></i>`).join('');
  const shownName = q && !r.dir ? pnEsc(r.n).replace(new RegExp(q,'ig'),(m)=>`<span style="color:var(--ac)">${m}</span>`) : r.n;
  return `<div class="pn-tree-row ${r.sel ? 'on' : ''}" style="height:${kind === 'vscode' ? 22 : 24}px;padding-left:${8+indent}px;color:${color};${r.hide ? 'display:none' : ''}">${guides}${chevron}${icon}<span class="name">${shownName}</span>${end}</div>`;
}
function pnFilteredRows(query, kind) {
  const matches = [
    { n:'pay.ts', path:'src/lib', icon:'typescript' }, { n:'PayButton.tsx', path:'src/components', icon:'react' },
  ];
  const mark = (name) => pnEsc(name).replace(new RegExp(query,'ig'),(m)=>`<span style="color:var(--ac)">${m}</span>`);
  return matches.map((m,i)=>`<div class="pn-tree-row ${i===0?'on':''}" style="height:28px;padding-left:8px">${pnFileIcon(m.n)}<span class="name">${mark(m.n)}</span><span class="ph sm trunc">${m.path}</span></div>`).join('');
}
function pnTree({ kind = 'zed', search = 'none', query = '', h = null } = {}) {
  const q = query.toLowerCase();
  let rows = PN_TREE_ROWS.map((r)=>pnTreeRow(r,kind,q)).join('');
  if ((search === 'field' || search === 'icon') && q) {
    rows = [
      { n: 'src', d: 0, dir: true, open: true },
      { n: 'components', d: 1, dir: true, open: true },
      { n: 'PayButton.tsx', d: 2 },
      { n: 'lib', d: 1, dir: true, open: true },
      { n: 'pay.ts', d: 2, sel: true },
    ].map((r)=>pnTreeRow(r,kind,q)).join('');
  }
  if (kind === 'crumbs') {
    rows = `<div class="row" style="height:28px;border-bottom:1px solid var(--bv);padding:0 10px;font-size:12px;justify-content:space-between"><span class="ph">storefront</span><span class="ph">›</span><span class="ph">src</span><span class="ph">›</span><span>lib</span></div>${pnTreeRow({n:'..',d:0},'zed')}${pnTreeRow({n:'cart.ts',d:0},'zed')}${pnTreeRow({n:'pay.ts',d:0,sel:true},'zed')}`;
  }
  if (kind === 'changed') {
    const changed = PN_TREE_ROWS.filter(r=>r.st).map(r=>`<div class="pn-tree-row" style="height:26px;padding-left:8px">${pnFileIcon(r.n)}<span class="name">${r.n}</span><span class="ph sm trunc">${r.d ? 'src/' + (r.d===3?'app/checkout':r.d===2?'lib':'components') : ''}</span><span class="gitst"><span class="okc">+${r.plus}</span> <span class="delc">−${r.minus}</span></span></div>`).join('');
    rows = `<div style="height:24px;padding:4px 8px 0;font-size:11px;color:var(--ph)">Changed · 5</div>${changed}<div style="height:1px;background:var(--bv);margin:5px 0"></div><div style="height:24px;padding:4px 8px 0;font-size:11px;color:var(--ph)">All files</div>` + PN_TREE_ROWS.map((r)=>pnTreeRow(r,'zed')).join('');
  }
  let head = '';
  if (search === 'field' || search === 'flat' || search === 'content') {
    const toggles = search === 'content' ? `<span class="ibtn sm">${ic('file','xs')}</span><span class="ibtn sm on">${ic('text-search','xs')}</span>` : '';
    head = `<div style="padding:6px"><div class="field ${q ? 'focus' : ''}" style="height:28px">${ic('search','sm mu')}<span class="grow ${q ? '' : 'ph'}">${q || 'Search files'}</span>${toggles}</div></div>`;
  } else if (search === 'icon') {
    head = q ? `<div style="padding:4px 6px"><div class="field focus" style="height:26px">${ic('search','sm mu')}<span class="grow">${q}</span>${ic('x','sm mu')}</div></div>` : `<div class="row" style="height:26px;padding:0 8px;font-size:11px;color:var(--ph)">Files<span class="grow"></span>${ibtn('search')}</div>`;
  }
  if (search === 'flat' && q) rows = pnFilteredRows(q,kind);
  if (search === 'content' && q) {
    const markLine = (line) => pnEsc(line).replace(new RegExp(q,'ig'),(m)=>`<span style="color:var(--ac)">${m}</span>`);
    const groups = [
      { file: 'pay.ts', path: 'src/lib', lines: [[12, 'export async function pay(cart: Cart) {'], [18, 'const result = await pay(cart)'], [24, 'export const pay = 1']] },
      { file: 'PayButton.tsx', path: 'src/components', lines: [[8, 'onClick={() => pay(cart)}']] },
      { file: 'page.tsx', path: 'src/app/checkout', lines: [[19, 'pay(cart).then(openReceipt)']] },
    ];
    rows = groups.map((g)=>`<div class="pn-tree-row" style="height:24px;padding-left:8px">${pnFileIcon(g.file)}<span class="name">${pnEsc(g.file).replace(new RegExp(q,'ig'),(m)=>`<span style="color:var(--ac)">${m}</span>`)}</span><span class="ph sm trunc">${g.path}</span><span class="gitst">${g.lines.length}</span></div>${g.lines.map(([n,line])=>`<div style="height:22px;padding-left:28px;font:11px/18px IBM Plex Mono,monospace;color:var(--mu);white-space:nowrap;overflow:hidden"><span class="ph">${n}</span>&nbsp; ${markLine(line)}</div>`).join('')}`).join('');
  }
  const typed = search === 'typed' && q ? `<div class="pop row" style="left:6px;bottom:6px;height:22px;align-items:center;padding:0 6px;gap:5px;font-size:11px;z-index:5">${ic('search','xs')}${q}</div>` : '';
  return `<div class="pn-tree" style="${h ? `height:${h}px;flex:none;` : ''}">${head}${rows}${typed}</div>`;
}

// Menus, settings and comparison miniatures.
function pnMenu(items, { left, top, w = 230 } = {}) {
  const html = items.map((it)=>{
    if (it === '-') return '<div class="hr"></div>';
    if (typeof it === 'string') return `<div class="it">${it}</div>`;
    if (it.lbl) return `<div class="lbl">${it.lbl}</div>`;
    const check = it.check !== undefined ? `<span style="width:14px;display:inline-flex;color:var(--t)">${it.check ? ic('check','sm') : ''}</span>` : '';
    return `<div class="it ${it.hl ? 'hl' : ''} ${it.dis ? 'dis' : ''}">${check}${it.icon ? ic(it.icon,'sm') : ''}<span class="grow trunc">${it.label}</span>${it.kb ? `<span class="kb">${it.kb}</span>` : ''}</div>`;
  }).join('');
  return `<div class="menu" style="left:${left}px;top:${top}px;width:${w}px">${html}</div>`;
}
function pnSeg(labels, on) { return `<span class="seg">${labels.map((l,i)=>`<span class="${i===on?'on':''}">${l}</span>`).join('')}</span>`; }
function pnSwitch(on) { return `<span style="width:26px;height:15px;border-radius:8px;flex:none;position:relative;background:${on?'var(--ac)':'#4a4f5a'}"><i style="position:absolute;top:2px;${on?'right:2px':'left:2px'};width:11px;height:11px;border-radius:50%;background:#fff"></i></span>`; }
function pnSettings({ w = 760, h = 420, nav = 'Appearance', title, rows } = {}) {
  const navs = ['General','Appearance','Threads','Subthreads','Agents','Machines'].map(n=>`<div class="row" style="height:30px;padding:0 10px;border-radius:5px;margin:0 6px;${n===nav?'background:var(--sel);color:var(--t)':'color:var(--mu)'};font-size:13px">${n}</div>`).join('');
  const bodyRows = rows.map(r=>`<div class="row" style="min-height:56px;padding:10px 14px;border-top:1px solid var(--bv);gap:14px;${r.hl?'box-shadow:inset 0 0 0 1px rgba(116,173,232,.35);background:rgba(116,173,232,.05)':''}"><div class="grow" style="min-width:0"><div style="font-size:14px">${r.label}</div><div class="sm" style="color:var(--mu);line-height:17px;margin-top:2px">${r.desc}</div></div><div style="flex:none">${r.control}</div></div>`).join('');
  return frame(`<div class="row" style="height:100%;align-items:stretch"><div class="col none" style="width:190px;background:var(--panel);border-right:1px solid var(--b);padding-top:8px">${navs}</div><div class="col grow" style="padding:16px 0 0"><div style="font-size:18px;font-weight:600;padding:0 16px 12px">${title}</div>${bodyRows}</div></div>`, { w, h });
}
function pnMinis(items, { w = 640, h = 250, nums = true } = {}) {
  const miniW = Math.floor((w - 48 - 24 * (items.length - 1)) / items.length);
  const winH = Math.round(miniW * .62);
  const mini = (item) => {
    const total = item.cols.reduce((n,c)=>n+(c.off?0:c.w),0);
    const cols = item.cols.filter(c=>!c.off).map(c=>{
      const pct = Math.max(c.w/total*100,4);
      let inner = '';
      if (c.kind==='sidebar') inner = [0,1,2].map(()=>'<div style="height:14px;border-radius:3px;background:rgba(169,175,188,.16);margin:5px"></div>').join('');
      else if (c.kind==='agent') inner = [0,1,2,3].map(()=>'<div style="height:7px;border-radius:2px;background:rgba(169,175,188,.16);margin:5px 7px 0"></div>').join('');
      else if (c.kind==='tabs') inner = `<div style="height:13px;background:var(--panel);border-bottom:1px solid var(--bv);display:flex;align-items:center;padding:0 3px;gap:3px;overflow:hidden">${(c.tabs||[]).map((t,i,all)=>{ const pinned=/^📌/.test(t); const last=i===all.length-1; return `<span style="font-size:9px;line-height:11px;color:${pinned?'var(--ac)':i?'var(--ph)':'var(--t)'};background:${i?'transparent':'var(--sel)'};border-radius:2px;padding:0 2px;white-space:nowrap;display:inline-flex;align-items:center;gap:2px;flex:${last?'0 1 auto':'none'};min-width:${last?'0':'auto'};overflow:${last?'hidden':'visible'};text-overflow:ellipsis">${pinned?'<svg class="i xs" viewBox="0 0 24 24" style="width:8px;height:8px"><path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/></svg>':''}${String(t).replace(/^📌/,'')}</span>`; }).join('')}</div>`;
      else inner = '<div style="height:34px;margin:8px 7px 0;border-bottom:1px solid rgba(169,175,188,.18)"></div><div style="height:20px;border:1px solid var(--b);border-radius:8px;margin:28px 12px 0"></div>';
      return `<div class="pn-minicol" style="width:${pct}%;background:${c.kind==='sidebar'||c.kind==='agent'?'var(--panel)':'var(--ed)'}">${inner}${nums?`<span class="pn-miniw">${c.w}</span>`:''}</div>`;
    }).join('');
    return `<div class="pn-mini" style="width:${miniW}px"><div style="font-size:12px;font-weight:500;height:17px;width:100%;text-align:center" class="trunc">${item.label}</div><div class="pn-miniwin" style="width:${miniW}px;height:${winH}px"><div class="pn-minititle"></div><div class="pn-minibody">${cols}</div></div><div style="font-size:11px;color:var(--mu);line-height:14px;text-align:center;width:100%;min-height:42px">${item.caption}</div></div>`;
  };
  return frame(`<div class="row" style="height:100%;align-items:center;background:var(--ed);padding:0 24px;gap:24px">${items.map(mini).join('')}</div>`,{w,h,style:'background:var(--ed)'});
}
