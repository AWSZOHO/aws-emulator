// SPDX-License-Identifier: CC0-1.0

//! What the WRITING SYSTEM of each language the modelled `LanguageCode` enum names
//! leaves the entity recogniser to read, and the name lists of the scripts whose
//! orthography carries no capital at all.
//!
//! RULE: a document is analysed in the language the request names, and what a
//! recogniser can read off a document is a property of the script that document is
//! written in. In a CASED script a capital away from the start of a sentence marks a
//! name, which is the evidence the recogniser's phrase rules rest on; in a script that
//! draws no case distinction there is no such evidence anywhere, so what places a name
//! there is LEXICAL — a name list spelling the name out, and the words a language
//! writes beside a name to say what kind of thing it names (the honorific after a
//! person, the word for a city after a place, the word for a company after a body).
//! Both are readings of the document's own characters; neither is a value matched out
//! of a request.
//!
//! Every list is a SUBSET: a gazetteer cannot be complete, and a name no list holds
//! falls through to the rules that read the characters around it, exactly as a name no
//! English lexicon holds does.

use super::*;

/// What one modelled `LanguageCode` value's writing system and orthography leave the
/// recogniser to read.
///
/// Every member is a property of the LANGUAGE rather than of a request, so the
/// profiles are static: a request names which of them reads its document and can
/// neither widen nor narrow one.
#[derive(Debug)]
pub(crate) struct Script {
    /// The modelled `LanguageCode` value.
    pub(crate) code: &'static str,
    /// Whether the script draws a case distinction, so that a capital can be evidence
    /// that a word names one particular thing.
    pub(crate) cased: bool,
    /// Whether the orthography writes every common noun with a capital, as German's
    /// does — where it does, a capital says nothing about any one word, so a span
    /// carrying no evidence but its capitals is no name.
    pub(crate) capitalises_common_nouns: bool,
    /// The name lists written in this language's own script, each with the modelled
    /// `EntityType` the names in it are typed as.
    pub(crate) gazetteer: &'static [(&'static [&'static str], &'static str)],
    /// The words this language writes AFTER a place name to say it names a place (the
    /// word for a city, a prefecture, a province).
    pub(crate) place_markers: &'static [&'static str],
    /// The words it writes after the name of a body to say it names one (the word for
    /// a company, a bank, a university).
    pub(crate) organization_markers: &'static [&'static str],
    /// The honorifics it writes AFTER a personal name.
    pub(crate) person_markers_after: &'static [&'static str],
    /// The honorifics it writes BEFORE one.
    pub(crate) person_markers_before: &'static [&'static str],
}

/// The reading of a CASED script carrying no name lists of its own: the Latin-script
/// languages, whose names the recogniser's own lexicons spell out and whose capitals
/// are what its phrase rules read.
const LATIN: Script = Script {
    code: "",
    cased: true,
    capitalises_common_nouns: false,
    gazetteer: &[],
    place_markers: &[],
    organization_markers: &[],
    person_markers_after: &[],
    person_markers_before: &[],
};

/// The reading of each value of the modelled `LanguageCode` enum
/// (`smithy_query(query="shape", shape="LanguageCode")`).
static SCRIPTS: &[Script] = &[
    Script {
        code: "en",
        ..LATIN
    },
    Script {
        code: "es",
        ..LATIN
    },
    Script {
        code: "fr",
        ..LATIN
    },
    Script {
        code: "it",
        ..LATIN
    },
    Script {
        code: "pt",
        ..LATIN
    },
    Script {
        // German writes every noun with a capital, so a capital marks no name.
        code: "de",
        capitalises_common_nouns: true,
        ..LATIN
    },
    Script {
        code: "ja",
        cased: false,
        capitalises_common_nouns: false,
        gazetteer: &[
            (JA_PLACES, TYPE_LOCATION),
            (JA_FAMILY_NAMES, TYPE_PERSON),
            (JA_ORGANIZATIONS, TYPE_ORGANIZATION),
        ],
        place_markers: &["市", "県", "都", "府", "区", "町", "村", "島", "山", "川"],
        organization_markers: &[
            "株式会社", "有限会社", "会社", "銀行", "大学", "病院", "工業", "製作所", "商会",
        ],
        person_markers_after: &["さん", "さま", "様", "氏", "君", "ちゃん", "先生"],
        person_markers_before: &[],
    },
    Script {
        code: "zh",
        cased: false,
        capitalises_common_nouns: false,
        gazetteer: &[
            (ZH_PLACES, TYPE_LOCATION),
            (ZH_ORGANIZATIONS, TYPE_ORGANIZATION),
        ],
        place_markers: &["市", "省", "县", "區", "区", "鎮", "镇", "村", "州", "島", "岛"],
        organization_markers: &[
            "有限公司", "公司", "银行", "銀行", "大学", "大學", "医院", "醫院", "集团", "集團",
        ],
        person_markers_after: &["先生", "女士", "小姐", "教授", "博士"],
        person_markers_before: &[],
    },
    Script {
        // Traditional-script Chinese: the same language read in the script the
        // traditional forms are written with, which the lists below carry beside the
        // simplified ones.
        code: "zh-TW",
        cased: false,
        capitalises_common_nouns: false,
        gazetteer: &[
            (ZH_PLACES, TYPE_LOCATION),
            (ZH_ORGANIZATIONS, TYPE_ORGANIZATION),
        ],
        place_markers: &["市", "省", "縣", "區", "鎮", "村", "州", "島"],
        organization_markers: &["有限公司", "公司", "銀行", "大學", "醫院", "集團"],
        person_markers_after: &["先生", "女士", "小姐", "教授", "博士"],
        person_markers_before: &[],
    },
    Script {
        code: "ko",
        cased: false,
        capitalises_common_nouns: false,
        gazetteer: &[
            (KO_PLACES, TYPE_LOCATION),
            (KO_ORGANIZATIONS, TYPE_ORGANIZATION),
        ],
        place_markers: &["특별시", "광역시", "자치도"],
        organization_markers: &["주식회사", "회사", "은행", "대학교", "병원", "그룹"],
        person_markers_after: &["씨", "님", "선생", "교수", "박사"],
        person_markers_before: &[],
    },
    Script {
        code: "ar",
        cased: false,
        capitalises_common_nouns: false,
        gazetteer: &[
            (AR_PLACES, TYPE_LOCATION),
            (AR_ORGANIZATIONS, TYPE_ORGANIZATION),
        ],
        place_markers: &[],
        organization_markers: &["شركة", "مصرف", "بنك", "جامعة", "مستشفى"],
        person_markers_after: &[],
        person_markers_before: &["السيد", "السيدة", "الدكتور", "الأستاذ", "الشيخ"],
    },
    Script {
        code: "hi",
        cased: false,
        capitalises_common_nouns: false,
        gazetteer: &[
            (HI_PLACES, TYPE_LOCATION),
            (HI_ORGANIZATIONS, TYPE_ORGANIZATION),
        ],
        place_markers: &["नगर", "शहर", "राज्य", "जिला"],
        organization_markers: &["लिमिटेड", "कंपनी", "बैंक", "विश्वविद्यालय", "अस्पताल"],
        person_markers_after: &["जी"],
        person_markers_before: &["श्री", "श्रीमती", "डॉ", "डॉक्टर", "प्रोफेसर"],
    },
];

/// How the language `code` is written, for the recogniser reading a document in it.
///
/// A value no profile is written for is read as a CASED script ([`LATIN`]), which is
/// the reading of every writing system that draws a case distinction: the enum
/// validation at the boundary admits only the values above, so this is the reading of
/// a value that never reaches a handler.
pub(crate) fn writing(code: &str) -> &'static Script {
    SCRIPTS
        .iter()
        .find(|script| script.code == code)
        .unwrap_or(&LATIN)
}

// ---------------------------------------------------------------------------
// Japanese.
// ---------------------------------------------------------------------------

/// Places, as Japanese writes them.
///
/// Source: the Japanese names of the countries of ISO 3166-1 that running Japanese
/// text carries, the prefectures and the cities of Japan that name one (the
/// ordinance-designated cities and the prefectural capitals), and the cities abroad
/// Japanese news text names.
const JA_PLACES: &[&str] = &[
    "日本", "中国", "韓国", "北朝鮮", "台湾", "米国", "アメリカ", "英国", "イギリス",
    "フランス", "ドイツ", "イタリア", "スペイン", "ポルトガル", "ロシア", "インド",
    "インドネシア", "タイ", "ベトナム", "フィリピン", "マレーシア", "シンガポール",
    "オーストラリア", "ニュージーランド", "カナダ", "メキシコ", "ブラジル", "アルゼンチン",
    "エジプト", "南アフリカ", "サウジアラビア", "トルコ", "ギリシャ", "オランダ", "ベルギー",
    "スイス", "オーストリア", "スウェーデン", "ノルウェー", "デンマーク", "フィンランド",
    "ポーランド", "ウクライナ", "北海道", "青森", "岩手", "宮城", "秋田", "山形", "福島",
    "茨城", "栃木", "群馬", "埼玉", "千葉", "東京", "神奈川", "新潟", "富山", "石川", "福井",
    "山梨", "長野", "岐阜", "静岡", "愛知", "三重", "滋賀", "京都", "大阪", "兵庫", "奈良",
    "和歌山", "鳥取", "島根", "岡山", "広島", "山口", "徳島", "香川", "愛媛", "高知", "福岡",
    "佐賀", "長崎", "熊本", "大分", "宮崎", "鹿児島", "沖縄", "横浜", "名古屋", "札幌", "神戸",
    "川崎", "仙台", "北九州", "浜松", "相模原", "金沢", "那覇", "盛岡", "宇都宮", "前橋",
    "水戸", "甲府", "津", "大津", "松江", "松山", "宇部", "堺", "上海", "北京", "香港",
    "ソウル", "ニューヨーク", "ロンドン", "パリ", "ベルリン", "ローマ", "マドリード",
];

/// Family names, as Japanese writes them.
///
/// Source: the most frequent Japanese family names. A name written with ONE character
/// is left out: without a lexical word boundary to read it against, one character of a
/// document is as readily the common word that character writes.
const JA_FAMILY_NAMES: &[&str] = &[
    "佐藤", "鈴木", "高橋", "田中", "伊藤", "渡辺", "山本", "中村", "小林", "加藤", "吉田",
    "山田", "佐々木", "山口", "松本", "井上", "木村", "斎藤", "斉藤", "清水", "山崎", "池田",
    "阿部", "橋本", "石川", "山下", "中島", "石井", "小川", "前田", "岡田", "長谷川", "藤田",
    "後藤", "近藤", "村上", "遠藤", "青木", "坂本", "福田", "太田", "西村", "藤井", "金子",
    "岡本", "藤原", "三浦", "中川", "中野", "原田", "小野", "田村", "竹内", "和田", "中山",
    "石田", "上田", "森田", "小島", "柴田", "原", "宮崎", "酒井", "工藤", "横山", "宮本",
    "内田", "高木", "安藤", "島田", "谷口", "大野", "高田", "丸山", "今井", "河野", "藤本",
    "村田", "武田", "上野", "杉山", "増田", "小山", "大塚", "平野", "菅原", "久保", "松田",
];

/// Bodies, as Japanese writes them.
///
/// Source: the Japanese names of the companies and institutions Japanese text names
/// without a legal-form word beside them. A SUBSET, for the reason stated at the top
/// of this file.
const JA_ORGANIZATIONS: &[&str] = &[
    "トヨタ", "ソニー", "任天堂", "日立", "東芝", "三菱", "三井", "住友", "富士通",
    "パナソニック", "日産", "ホンダ", "楽天", "キヤノン", "シャープ", "ヤマハ", "資生堂",
    "日本銀行", "東京大学", "京都大学", "早稲田大学", "慶應義塾大学",
];

// ---------------------------------------------------------------------------
// Chinese, in both the simplified and the traditional script.
// ---------------------------------------------------------------------------

/// Places, as Chinese writes them, in the simplified and the traditional forms.
///
/// Source: the Chinese names of the countries of ISO 3166-1 that running Chinese text
/// carries, the province-level divisions and the most populous cities of China, and
/// the cities abroad Chinese news text names.
const ZH_PLACES: &[&str] = &[
    "中国", "中國", "日本", "韩国", "韓國", "美国", "美國", "英国", "英國", "法国", "法國",
    "德国", "德國", "意大利", "西班牙", "葡萄牙", "俄罗斯", "俄羅斯", "印度", "印尼", "泰国",
    "泰國", "越南", "菲律宾", "菲律賓", "马来西亚", "馬來西亞", "新加坡", "澳大利亚",
    "澳大利亞", "加拿大", "墨西哥", "巴西", "阿根廷", "埃及", "南非", "沙特阿拉伯", "土耳其",
    "希腊", "希臘", "荷兰", "荷蘭", "比利时", "比利時", "瑞士", "奥地利", "奧地利", "瑞典",
    "挪威", "丹麦", "丹麥", "芬兰", "芬蘭", "波兰", "波蘭", "北京", "上海", "广州", "廣州",
    "深圳", "天津", "重庆", "重慶", "成都", "武汉", "武漢", "西安", "杭州", "南京", "苏州",
    "蘇州", "青岛", "青島", "沈阳", "瀋陽", "大连", "大連", "厦门", "廈門", "长沙", "長沙",
    "郑州", "鄭州", "济南", "濟南", "哈尔滨", "哈爾濱", "昆明", "合肥", "福州", "无锡",
    "無錫", "宁波", "寧波", "香港", "澳门", "澳門", "台湾", "台灣", "台北", "高雄", "台中",
    "台南", "新竹", "桃园", "桃園", "基隆", "东京", "東京", "纽约", "紐約", "伦敦", "倫敦",
    "巴黎", "柏林", "罗马", "羅馬", "首尔", "首爾",
];

/// Bodies, as Chinese writes them.
///
/// Source: the Chinese names of the companies and institutions Chinese text names
/// without a legal-form word beside them. A SUBSET, for the reason stated at the top
/// of this file.
const ZH_ORGANIZATIONS: &[&str] = &[
    "阿里巴巴", "腾讯", "騰訊", "百度", "华为", "華為", "小米", "联想", "聯想", "海尔",
    "海爾", "中石油", "中石化", "中国银行", "中國銀行", "工商银行", "工商銀行", "北京大学",
    "北京大學", "清华大学", "清華大學", "复旦大学", "復旦大學", "台积电", "台積電", "鸿海",
    "鴻海",
];

// ---------------------------------------------------------------------------
// Korean.
// ---------------------------------------------------------------------------

/// Places, as Korean writes them.
///
/// Source: the Korean names of the countries of ISO 3166-1 that running Korean text
/// carries, the metropolitan cities and provinces of South Korea, and the cities
/// abroad Korean news text names.
const KO_PLACES: &[&str] = &[
    "한국", "대한민국", "북한", "일본", "중국", "미국", "영국", "프랑스", "독일",
    "이탈리아", "스페인", "포르투갈", "러시아", "인도", "인도네시아", "태국", "베트남",
    "필리핀", "말레이시아", "싱가포르", "호주", "캐나다", "멕시코", "브라질", "아르헨티나",
    "이집트", "남아프리카", "사우디아라비아", "터키", "그리스", "네덜란드", "벨기에",
    "스위스", "오스트리아", "스웨덴", "노르웨이", "덴마크", "핀란드", "폴란드", "서울",
    "부산", "인천", "대구", "대전", "광주", "울산", "세종", "수원", "성남", "고양", "용인",
    "창원", "청주", "전주", "천안", "안산", "안양", "포항", "제주", "강원", "경기", "충청",
    "전라", "경상", "도쿄", "베이징", "상하이", "뉴욕", "런던", "파리", "베를린", "로마",
];

/// Bodies, as Korean writes them.
///
/// Source: the Korean names of the companies and institutions Korean text names
/// without a legal-form word beside them. A SUBSET, for the reason stated at the top
/// of this file.
const KO_ORGANIZATIONS: &[&str] = &[
    "삼성", "현대", "엘지", "에스케이", "롯데", "한화", "카카오", "네이버", "포스코",
    "한국은행", "서울대학교", "연세대학교", "고려대학교",
];

// ---------------------------------------------------------------------------
// Arabic.
// ---------------------------------------------------------------------------

/// Places, as Arabic writes them.
///
/// Source: the Arabic names of the countries of ISO 3166-1 that running Arabic text
/// carries, the capitals and the most populous cities of the Arabic-speaking
/// countries, and the cities abroad Arabic news text names.
const AR_PLACES: &[&str] = &[
    "مصر",
    "القاهرة",
    "الإسكندرية",
    "السعودية",
    "الرياض",
    "جدة",
    "مكة",
    "المدينة",
    "الإمارات",
    "دبي",
    "أبوظبي",
    "الشارقة",
    "قطر",
    "الدوحة",
    "الكويت",
    "البحرين",
    "المنامة",
    "عمان",
    "مسقط",
    "الأردن",
    "لبنان",
    "بيروت",
    "سوريا",
    "دمشق",
    "حلب",
    "العراق",
    "بغداد",
    "البصرة",
    "فلسطين",
    "القدس",
    "غزة",
    "المغرب",
    "الرباط",
    "الدار البيضاء",
    "مراكش",
    "الجزائر",
    "تونس",
    "ليبيا",
    "طرابلس",
    "السودان",
    "الخرطوم",
    "اليمن",
    "صنعاء",
    "موريتانيا",
    "الصومال",
    "تركيا",
    "إسطنبول",
    "أنقرة",
    "إيران",
    "طهران",
    "فرنسا",
    "باريس",
    "بريطانيا",
    "لندن",
    "ألمانيا",
    "برلين",
    "إسبانيا",
    "مدريد",
    "إيطاليا",
    "روما",
    "اليابان",
    "طوكيو",
    "الصين",
    "بكين",
    "الهند",
    "أمريكا",
    "نيويورك",
    "واشنطن",
];

/// Bodies, as Arabic writes them.
///
/// Source: the Arabic names of the institutions Arabic text names without a
/// legal-form word beside them. A SUBSET, for the reason stated at the top of this
/// file.
const AR_ORGANIZATIONS: &[&str] = &[
    "أرامكو",
    "الجزيرة",
    "جامعة القاهرة",
    "الأزهر",
    "البنك المركزي",
    "الأمم المتحدة",
    "جامعة الدول العربية",
];

// ---------------------------------------------------------------------------
// Hindi.
// ---------------------------------------------------------------------------

/// Places, as Hindi writes them.
///
/// Source: the Hindi names of the countries of ISO 3166-1 that running Hindi text
/// carries, the states and the most populous cities of India, and the cities abroad
/// Hindi news text names.
const HI_PLACES: &[&str] = &[
    "भारत",
    "दिल्ली",
    "नई दिल्ली",
    "मुंबई",
    "कोलकाता",
    "चेन्नई",
    "बेंगलुरु",
    "हैदराबाद",
    "पुणे",
    "अहमदाबाद",
    "जयपुर",
    "लखनऊ",
    "कानपुर",
    "नागपुर",
    "पटना",
    "भोपाल",
    "इंदौर",
    "सूरत",
    "चंडीगढ़",
    "अमृतसर",
    "वाराणसी",
    "आगरा",
    "कश्मीर",
    "केरल",
    "पंजाब",
    "गुजरात",
    "बिहार",
    "राजस्थान",
    "महाराष्ट्र",
    "कर्नाटक",
    "ओडिशा",
    "असम",
    "गोवा",
    "पाकिस्तान",
    "नेपाल",
    "बांग्लादेश",
    "श्रीलंका",
    "चीन",
    "जापान",
    "अमेरिका",
    "रूस",
    "फ्रांस",
    "जर्मनी",
    "इटली",
    "ब्रिटेन",
    "लंदन",
    "पेरिस",
    "टोक्यो",
    "न्यूयॉर्क",
    "बीजिंग",
];

/// Bodies, as Hindi writes them.
///
/// Source: the Hindi names of the institutions Hindi text names without a legal-form
/// word beside them. A SUBSET, for the reason stated at the top of this file.
const HI_ORGANIZATIONS: &[&str] = &[
    "रिलायंस",
    "टाटा",
    "इंफोसिस",
    "विप्रो",
    "भारतीय रिज़र्व बैंक",
    "भारतीय स्टेट बैंक",
    "दिल्ली विश्वविद्यालय",
];
