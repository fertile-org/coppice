import type { Pages } from './en';

export const locale = 'zh-hk';

/** 繁體中文（香港） homepage and download copy. Keys mirror `./en.ts`; anything missing stays English. */
export const pages: Pages = {
  home: {
    title: 'Coppice：多代理程式設計的桌面軟件',
    description:
      'Coppice 是多代理程式設計的桌面軟件。你寫工單、批准計劃，並接受 diff。Claude Code、Codex、Cursor 以及其他 6 個代理在你的電腦上執行。',
    worksWith: '支援',
    agentsNamed: 'Claude Code、Codex、Cursor，以及',
    agentsMore: '另外 6 個',
    h1: '僱用專家，你來拍板。',
    lede: '這是多代理程式設計的桌面軟件。你的 PM 代理起草計劃。專業代理並行構建。全程由你把關。',
    hero: {
      stillAlt: 'Coppice 看板，上面是 awesome-app 倉庫的工單',
      videoAlt:
        'Coppice：寫一個工單，比較設計方案，批准 PM 代理起草的計劃，讓代理構建和測試，然後對 diff 發表評論。全程由你把關。',
    },
    support: '開源（Apache 2.0）。本地執行，無需 Coppice 帳號。',
    downloads: {
      mac: '下載 macOS 版（Apple Silicon）',
      linux: '下載 Linux 版（.deb）',
      docs: '閱讀文件',
    },
    howTitle: '工作方式',
    steps: [
      {
        title: '和 PM 代理一起規劃',
        body: 'PM 代理閱讀工單並起草計劃：做法、步驟，以及如何檢查這次改動。開始寫程式碼之前，你先批准這份計劃。',
        imageAlt: '深色模式開關的計劃審查。PM 代理是負責人，提議的計劃列出了做法和步驟。',
      },
      {
        title: '批准設計',
        body: '當工單會改變人們看到的介面時，代理會給出幾個版面，並標出它推薦的一個。你選定一個，計劃就照這個選擇來寫。',
        imageAlt: 'Settings 主題控件的設計方案，有三種版面，以及推薦開關的預覽。',
      },
      {
        title: '讓代理去構建',
        body: '專業代理負責構建、審查和測試。每個工單都有自己的 git worktree，並行的工作不會碰到你的主檢出目錄。執行過程中你可以跟着看。',
        imageAlt: '看板，上面有進行中、審查中、測試中，以及等人處理的工單。',
      },
      {
        title: '看看改動是怎樣檢查的',
        body: '工單列出計劃裏每一項要檢查的事、檢查方式，以及介面的截圖。接受這項工作之前，你能看到改動實際是甚麼樣子。',
        imageAlt: '深色模式開關的 QA evidence。三項檢查都標為已符合，每項都有一句說明和 Settings 的截圖。',
      },
      {
        title: '審查程式碼改動',
        body: '在應用裏閱讀 diff，可以評論任意一行。你接受之前，甚麼都不算完成。接受和合併是兩件分開的事。',
        imageAlt: '主題開關的程式碼審查：已批准的計劃、改動的檔案，以及 diff 某一行上的評論。',
      },
    ],
    whyTitle: '為甚麼選擇 Coppice',
    reasons: [
      {
        title: '每個角色都用合適的模型。',
        body: '每個代理各自選擇 CLI 和模型。用最強的模型做規劃和審查，用更快的模型寫程式碼，全都在同一塊看板上。',
      },
      {
        title: '不用再在終端之間來回切換。',
        body: '每個代理的工作都是同一塊看板上的一張卡片。受阻的工單和等你審查的工作一目瞭然，你知道哪裏需要你。',
      },
      {
        title: '在落地之前發現錯誤。',
        body: '每個改動都會以 diff 的形式在應用裏等你審查。你接受之前，甚麼都不算完成；你接受的內容，就是最終合併的內容。',
      },
      {
        title: '不用再多一份訂閱。',
        body: 'Coppice 驅動的是你已經付費的 CLI：Claude Code、Codex、Cursor，以及另外 6 個。',
      },
    ],
    notTitle: '它不是甚麼',
    notItems: ['不是雲端程式設計服務', '不是 Jira 的替代品', '不是「告訴代理一句，就拿到成品」'],
  },
  download: {
    title: '下載 Coppice',
    metaTitle: '下載 Coppice（macOS 和 Linux）',
    description:
      '下載 Coppice：免費開源的多代理程式設計桌面軟件，支援 macOS（Apple Silicon 或 Intel）和 Linux。本地執行，無需 Coppice 帳號。',
    intro: '免費，在你自己的電腦上執行，無需 Coppice 帳號。',
    groups: [
      {
        note: '不確定你的 Mac 是哪種？開啟蘋果選單 → 關於本機。如果顯示「晶片」，請選擇 Apple Silicon；如果顯示「處理器」，請選擇 Intel。',
        rows: [
          { name: 'macOS (Apple Silicon)', label: '下載 .dmg' },
          { name: 'macOS (Intel)', label: '下載 .dmg' },
        ],
      },
      {
        rows: [
          { name: 'Linux (x64)', label: '下載 .deb' },
          { name: 'Linux (ARM64)', label: '下載 .deb' },
        ],
      },
      {
        rows: [{ name: 'Windows 11', label: '經 WSL 安裝' }],
      },
    ],
    checksum: {
      before: '可用 ',
      sumsLabel: 'SHA256SUMS',
      between: ' 校驗下載的檔案。做法見',
      installLabel: '安裝',
      after: '文件。',
    },
    next: {
      before: '接着請按',
      label: '安裝步驟',
      after: '。',
    },
  },
};
