// SPDX-License-Identifier: CC0-1.0

//! One word-class lexicon and one set of word-formation rules per language the
//! modelled `SyntaxLanguageCode` enum names.
//!
//! RULE: the part-of-speech analysis of a document is made in the LANGUAGE the
//! request names, so every value of the enum has the resources the tagger reads a
//! document by — the closed classes of that language, the words of its open classes
//! the morphology cannot reach, the endings its word formation marks a class with,
//! and the facts about its orthography a reading of a capital depends on. The tagger
//! itself, the cues it weighs and the contextual rules it resolves readings with are
//! the SAME for every language ([`super::analyse`]): what differs between two
//! languages is the words and the endings, which is what a [`Lang`] holds.
//!
//! Each list is a closed class of the language it belongs to, named for the Universal
//! Dependencies v2 definition of the tag it is read as
//! (<https://universaldependencies.org/u/pos/>), which is the tag set Comprehend
//! reports. The members are the frequent words of each class; a word no list holds is
//! read from its own word formation and from the position it stands in, exactly as an
//! English word no list holds is.
//!
//! The English resources are the tables beside the tagger in the parent module, so
//! nothing about the language this service already read changes with this file.

use super::*;

/// What ONE language's own words and word formation say about the words of a
/// document, for the tagger and the contextual rules that read it.
///
/// Every member is a property of the LANGUAGE rather than of a request, so the
/// profiles are static: a request names which of them reads its document and can
/// neither widen nor narrow one.
#[derive(Debug)]
pub struct Lang {
    /// The modelled `SyntaxLanguageCode` value this profile is the language of.
    pub(crate) code: &'static str,
    /// The word classes, in the order a word more than one of them claims is
    /// resolved — see [`super::LEXICON`], which is this list for English.
    pub(crate) lexicon: &'static [(&'static str, &'static [&'static str])],
    /// The verb stems regular inflections are derived from
    /// ([`Tagger::is_inflected_verb`]).
    pub(crate) verbs: &'static [&'static str],
    /// The language's own COMMON-NOUN class: words that name a kind of thing
    /// wherever they stand, whatever case the document writes them in.
    pub(crate) common_nouns: &'static [&'static str],
    /// The derivational endings that mark a class, longest first, as
    /// [`super::SUFFIX_RULES`] states them for English.
    pub(crate) suffix_rules: &'static [(&'static str, &'static str)],
    /// The clitics the word rules keep attached to their host word, whose STEM
    /// carries the readings.
    pub(crate) clitics: &'static [&'static str],
    /// The articles: the determiners a word standing straight behind one is read as
    /// the noun of ([`super::resolve_noun_phrases`]).
    pub(crate) articles: &'static [&'static str],
    /// The forms of the language's copula, which is what the predicative rule reads a
    /// clause's predicate off ([`super::resolve_predicative`]).
    pub(crate) copula_forms: &'static [&'static str],
    /// The auxiliaries that head a verb group ([`super::resolve_auxiliaries`]).
    pub(crate) auxiliaries: &'static [&'static str],
    /// The adverbs that modify a DEGREE, which only an adjective has.
    pub(crate) degree_adverbs: &'static [&'static str],
    /// The endings a participle carries.
    pub(crate) participle_endings: &'static [&'static str],
    /// The endings the form that names an action carries (English's gerund).
    pub(crate) gerund_endings: &'static [&'static str],
    /// The inflections a FINITE verb form carries, read on a word no class claims to
    /// tell a clause's predicate from a further noun standing in it.
    pub(crate) finite_verb_endings: &'static [&'static str],
    /// The endings a PLURAL noun is written with, and the endings a SINGULAR word
    /// happens to carry that those must not be read on.
    pub(crate) plural_endings: &'static [&'static str],
    pub(crate) plural_exceptions: &'static [&'static str],
    /// Whether the orthography writes every common noun with a capital, as German's
    /// does.
    ///
    /// Where it does, a capital is NO evidence that a word names one particular
    /// thing: the writer had to put it there whatever class the word belongs to, so
    /// the word is read from its own classes and from its position, exactly as a word
    /// opening a sentence is in a language that capitalises only names.
    pub(crate) capitalises_common_nouns: bool,
}

/// Every language this service's part-of-speech analysis has resources for: the whole
/// of the modelled `SyntaxLanguageCode` enum
/// (`smithy_query(query="shape", shape="SyntaxLanguageCode")`).
pub(crate) static LANGUAGES: &[&Lang] = &[&ENGLISH, &SPANISH, &FRENCH, &GERMAN, &ITALIAN, &PORTUGUESE];

/// The profile for `code`, or `None` for a value no profile is written for — which
/// `DetectSyntax` never meets, since the enum validation at the boundary admits only
/// the values above, and which the operations analysing a wider `LanguageCode` enum
/// do (`DetectEntities` reads a document in a language whose script the tagger has no
/// lexicon for).
pub(crate) fn language(code: &str) -> Option<&'static Lang> {
    LANGUAGES
        .iter()
        .copied()
        .find(|language| language.code == code)
}

// ---------------------------------------------------------------------------
// English — the tables beside the tagger in the parent module.
// ---------------------------------------------------------------------------

static ENGLISH: Lang = Lang {
    code: "en",
    lexicon: LEXICON,
    verbs: VERBS,
    common_nouns: COMMON_NOUNS,
    suffix_rules: SUFFIX_RULES,
    clitics: CLITICS,
    articles: ARTICLES,
    copula_forms: COPULA_FORMS,
    auxiliaries: AUXILIARIES,
    degree_adverbs: DEGREE_ADVERBS,
    participle_endings: PARTICIPLE_ENDINGS,
    gerund_endings: &[GERUND_ENDING],
    finite_verb_endings: FINITE_VERB_ENDINGS,
    plural_endings: &["s"],
    plural_exceptions: &["ss", "us", "is"],
    capitalises_common_nouns: false,
};

// ---------------------------------------------------------------------------
// Spanish.
// ---------------------------------------------------------------------------

const ES_AUXILIARIES: &[&str] = &[
    "soy", "eres", "es", "somos", "sois", "son", "era", "eras", "éramos", "eran", "fui", "fue",
    "fuimos", "fueron", "seré", "será", "serán", "sea", "sean", "ser", "sido", "siendo", "estoy",
    "estás", "está", "estamos", "están", "estaba", "estaban", "estuvo", "estuvieron", "esté",
    "estar", "he", "has", "ha", "hemos", "han", "había", "habían", "hubo", "habrá", "habrán",
    "haber", "haya", "puede", "pueden", "podía", "podrá", "debe", "deben", "debía",
];

const ES_DETERMINERS: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "lo", "este", "esta", "estos", "estas",
    "ese", "esa", "esos", "esas", "aquel", "aquella", "aquellos", "aquellas", "mi", "mis", "tu",
    "tus", "su", "sus", "nuestro", "nuestra", "nuestros", "nuestras", "vuestro", "vuestra",
    "algún", "alguna", "algunos", "algunas", "ningún", "ninguna", "cada", "todo", "toda", "todos",
    "todas", "otro", "otra", "otros", "otras", "mucho", "mucha", "muchos", "muchas", "poco",
    "poca", "pocos", "pocas", "varios", "varias", "cualquier", "ambos", "ambas", "qué", "cuál",
    "cuáles", "cuyo", "cuya",
];

const ES_PRONOUNS: &[&str] = &[
    "yo", "me", "mí", "conmigo", "tú", "te", "ti", "usted", "ustedes", "él", "ella", "ello",
    "le", "se", "sí", "nosotros", "nosotras", "nos", "vosotros", "vosotras", "os", "ellos",
    "ellas", "les", "quien", "quienes", "que", "cual", "cuales", "alguien", "nadie", "algo",
    "nada", "esto", "eso", "aquello",
];

const ES_PREPOSITIONS: &[&str] = &[
    "a", "ante", "bajo", "con", "contra", "de", "desde", "durante", "en", "entre", "hacia",
    "hasta", "mediante", "para", "por", "según", "sin", "sobre", "tras", "al", "del", "excepto",
    "salvo",
];

const ES_SUBORDINATING: &[&str] = &[
    "que", "si", "porque", "aunque", "mientras", "cuando", "cuanto", "como", "pues", "apenas",
    "conforme", "aunque", "siempre",
];

const ES_COORDINATING: &[&str] = &["y", "e", "o", "u", "ni", "pero", "sino", "mas"];

const ES_ADVERBS: &[&str] = &[
    "no", "sí", "ya", "aún", "todavía", "siempre", "nunca", "jamás", "también", "tampoco", "muy",
    "más", "menos", "bastante", "demasiado", "casi", "solo", "sólo", "solamente", "apenas",
    "quizá", "quizás", "acaso", "aquí", "allí", "allá", "ahí", "ahora", "antes", "después",
    "luego", "hoy", "ayer", "mañana", "pronto", "tarde", "temprano", "bien", "mal", "así",
    "además", "entonces", "incluso", "arriba", "abajo", "cerca", "lejos", "dentro", "fuera",
    "juntos", "realmente", "especialmente", "generalmente", "finalmente", "actualmente",
];

const ES_INTERJECTIONS: &[&str] = &[
    "hola", "adiós", "gracias", "perdón", "ojalá", "vaya", "oye", "eh", "ay", "bravo", "claro",
];

const ES_NUMBERS: &[&str] = &[
    "cero", "uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve", "diez",
    "once", "doce", "trece", "catorce", "quince", "dieciséis", "veinte", "treinta", "cuarenta",
    "cincuenta", "sesenta", "setenta", "ochenta", "noventa", "cien", "ciento", "mil", "millón",
    "millones",
];

const ES_ADJECTIVES: &[&str] = &[
    "bueno", "buena", "buenos", "buenas", "malo", "mala", "grande", "grandes", "pequeño",
    "pequeña", "nuevo", "nueva", "nuevos", "nuevas", "viejo", "vieja", "joven", "alto", "alta",
    "bajo", "baja", "largo", "larga", "corto", "corta", "primero", "primera", "último", "última",
    "mismo", "misma", "diferente", "importante", "posible", "difícil", "fácil", "claro", "libre",
    "lleno", "vacío", "fuerte", "débil", "feliz", "triste", "caliente", "frío", "rápido", "lento",
    "rojo", "azul", "verde", "amarillo", "negro", "blanco", "bonito", "bonita", "feo", "mejor",
    "peor", "caro", "barato", "rico", "pobre", "verdadero", "falso", "real", "principal", "local",
    "entero", "único", "muerto", "vivo", "pesado", "limpio", "sucio", "seco", "dulce", "amargo",
    "enorme", "seguro", "enfermo", "cansado", "ocupado", "listo", "famoso", "moderno", "antiguo",
    "extranjero", "legal", "correcto", "simple", "complejo", "serio", "divertido", "extraño",
    "normal", "perfecto", "cierto", "próximo", "pasado", "actual", "reciente", "disponible",
];

const ES_VERBS: &[&str] = &[
    "tener", "tiene", "tienen", "tenía", "tuvo", "tenido", "hacer", "hace", "hacen", "hacía",
    "hizo", "hecho", "decir", "dice", "dicen", "decía", "dijo", "dicho", "ir", "va", "van", "iba",
    "ido", "ver", "ve", "ven", "veía", "vio", "visto", "dar", "da", "dan", "daba", "dio", "dado",
    "saber", "sabe", "saben", "sabía", "supo", "sabido", "querer", "quiere", "quieren", "quería",
    "quiso", "querido", "llegar", "llega", "llegan", "llegaba", "llegó", "llegado", "pasar",
    "pasa", "pasan", "pasaba", "pasó", "poner", "pone", "ponen", "ponía", "puso", "puesto",
    "parecer", "parece", "parecen", "parecía", "quedar", "queda", "quedan", "quedó", "creer",
    "cree", "creen", "creía", "creyó", "creído", "hablar", "habla", "hablan", "hablaba", "habló",
    "hablado", "llevar", "lleva", "llevan", "llevaba", "llevó", "dejar", "deja", "dejan", "dejó",
    "seguir", "sigue", "siguen", "seguía", "siguió", "seguido", "encontrar", "encuentra",
    "encuentran", "encontró", "encontrado", "llamar", "llama", "llaman", "llamó", "llamado",
    "venir", "viene", "vienen", "venía", "vino", "venido", "pensar", "piensa", "piensan", "pensó",
    "pensado", "salir", "sale", "salen", "salía", "salió", "salido", "volver", "vuelve",
    "vuelven", "volvió", "vuelto", "tomar", "toma", "toman", "tomó", "tomado", "conocer",
    "conoce", "conocen", "conoció", "conocido", "vivir", "vive", "viven", "vivía", "vivió",
    "vivido", "sentir", "siente", "sienten", "sintió", "tratar", "trata", "tratan", "trató",
    "mirar", "mira", "miran", "miró", "contar", "cuenta", "cuentan", "contó", "empezar",
    "empieza", "empiezan", "empezó", "esperar", "espera", "esperan", "esperó", "buscar", "busca",
    "buscan", "buscó", "buscado", "existir", "existe", "existen", "entrar", "entra", "entran",
    "entró", "trabajar", "trabaja", "trabajan", "trabajaba", "trabajó", "trabajado", "escribir",
    "escribe", "escriben", "escribió", "escrito", "perder", "pierde", "pierden", "perdió",
    "producir", "produce", "producen", "ocurrir", "ocurre", "ocurren", "recibir", "recibe",
    "reciben", "recibió", "recibido", "comer", "come", "comen", "comía", "comió", "comido",
    "beber", "bebe", "beben", "bebió", "bebido", "correr", "corre", "corren", "corrió", "leer",
    "lee", "leen", "leyó", "leído", "abrir", "abre", "abren", "abrió", "abierto", "usar", "usa",
    "usan", "usó", "usado", "comprar", "compra", "compran", "compró", "comprado", "vender",
    "vende", "venden", "vendió", "vendido", "pagar", "paga", "pagan", "pagó", "pagado", "enviar",
    "envía", "envían", "envió", "enviado", "aprender", "aprende", "aprenden", "aprendió",
    "estudiar", "estudia", "estudian", "estudió", "jugar", "juega", "juegan", "jugó", "cantar",
    "canta", "cantan", "cantó", "bailar", "baila", "bailan", "dormir", "duerme", "duermen",
    "comenzar", "comienza", "comienzan", "comenzó", "terminar", "termina", "terminan", "terminó",
    "necesitar", "necesita", "necesitan", "necesitó", "ayudar", "ayuda", "ayudan", "ayudó",
    "incluir", "incluye", "incluyen", "permitir", "permite", "permiten", "mostrar", "muestra",
    "muestran", "mostró", "ofrecer", "ofrece", "ofrecen", "ofreció", "cambiar", "cambia",
    "cambian", "cambió", "crear", "crea", "crean", "creó", "creado", "formar", "forma", "forman",
    "decidir", "decide", "deciden", "decidió", "añadir", "añade", "añaden", "preguntar",
    "pregunta", "preguntan", "preguntó", "responder", "responde", "responden", "respondió",
    "considerar", "considera", "consideran", "presentar", "presenta", "presentan", "realizar",
    "realiza", "realizan", "utilizar", "utiliza", "utilizan", "desarrollar", "desarrolla",
    "mantener", "mantiene", "mantienen", "obtener", "obtiene", "obtienen", "conseguir",
    "consigue", "consiguen", "establecer", "establece", "aparecer", "aparece", "aparecen",
    "convertir", "convierte", "reducir", "reduce", "reducen",
];

const ES_COMMON_NOUNS: &[&str] = &[
    "año", "años", "día", "días", "vez", "veces", "tiempo", "hombre", "mujer", "niño", "niña",
    "persona", "personas", "gente", "familia", "casa", "ciudad", "país", "mundo", "parte",
    "lugar", "trabajo", "empresa", "cliente", "clientes", "producto", "productos", "servicio",
    "servicios", "precio", "dinero", "cuenta", "pedido", "informe", "datos", "información",
    "sistema", "equipo", "proyecto", "problema", "solución", "pregunta", "respuesta", "correo",
    "teléfono", "dirección", "calle", "número", "nombre", "vida", "agua", "comida", "coche",
    "libro", "escuela", "hora", "semana", "mes", "noche", "mañana", "tarde", "idioma", "palabra",
    "frase", "texto", "página", "archivo", "usuario", "usuarios", "red", "mercado", "banco",
    "pago", "factura", "contrato", "oficina", "sucursal", "reunión", "mensaje", "aviso",
    "entrega", "envío", "pedidos", "derecho", "forma", "manera", "razón", "resultado",
    "resultados", "nivel", "estado", "grupo", "punto", "caso", "ejemplo",
];

const ES_SUFFIX_RULES: &[(&str, &str)] = &[
    ("mente", "ADV"),
    ("miento", "NOUN"),
    ("iendo", "VERB"),
    ("ación", "NOUN"),
    ("encia", "NOUN"),
    ("ancia", "NOUN"),
    ("ando", "VERB"),
    ("endo", "VERB"),
    ("able", "ADJ"),
    ("ible", "ADJ"),
    ("ción", "NOUN"),
    ("sión", "NOUN"),
    ("ismo", "NOUN"),
    ("ista", "NOUN"),
    ("anza", "NOUN"),
    ("dad", "NOUN"),
    ("tad", "NOUN"),
    ("eza", "NOUN"),
    ("ura", "NOUN"),
    ("aje", "NOUN"),
    ("oso", "ADJ"),
    ("osa", "ADJ"),
    ("ivo", "ADJ"),
    ("iva", "ADJ"),
    ("ado", "VERB"),
    ("ido", "VERB"),
];

static SPANISH: Lang = Lang {
    code: "es",
    lexicon: &[
        ("AUX", ES_AUXILIARIES),
        ("DET", ES_DETERMINERS),
        ("PRON", ES_PRONOUNS),
        ("ADP", ES_PREPOSITIONS),
        ("SCONJ", ES_SUBORDINATING),
        ("CCONJ", ES_COORDINATING),
        ("ADV", ES_ADVERBS),
        ("INTJ", ES_INTERJECTIONS),
        ("NUM", ES_NUMBERS),
        ("ADJ", ES_ADJECTIVES),
        ("VERB", ES_VERBS),
    ],
    verbs: ES_VERBS,
    common_nouns: ES_COMMON_NOUNS,
    suffix_rules: ES_SUFFIX_RULES,
    clitics: &[],
    articles: &["el", "la", "los", "las", "un", "una", "unos", "unas"],
    copula_forms: &[
        "soy", "eres", "es", "somos", "sois", "son", "era", "eran", "fue", "fueron", "será",
        "serán", "sea", "estoy", "estás", "está", "estamos", "están", "estaba", "estaban",
        "estuvo", "estuvieron",
    ],
    auxiliaries: ES_AUXILIARIES,
    degree_adverbs: &[
        "muy", "tan", "bastante", "demasiado", "sumamente", "extremadamente", "realmente",
        "especialmente", "particularmente", "ligeramente",
    ],
    participle_endings: &["ado", "ido"],
    gerund_endings: &["ando", "iendo"],
    finite_verb_endings: &["aba", "aban", "ía", "ían", "ó", "aron", "ieron"],
    plural_endings: &["s"],
    plural_exceptions: &["ís", "ús"],
    capitalises_common_nouns: false,
};

// ---------------------------------------------------------------------------
// French.
// ---------------------------------------------------------------------------

const FR_AUXILIARIES: &[&str] = &[
    "suis", "es", "est", "sommes", "êtes", "sont", "était", "étaient", "étais", "fut", "furent",
    "sera", "seront", "soit", "soient", "être", "été", "ai", "as", "a", "avons", "avez", "ont",
    "avait", "avaient", "eu", "aura", "auront", "avoir", "peux", "peut", "peuvent", "pouvait",
    "pourra", "doit", "doivent", "devait", "vais", "va", "vont", "allait",
];

const FR_DETERMINERS: &[&str] = &[
    "le", "la", "les", "un", "une", "des", "du", "au", "aux", "ce", "cet", "cette", "ces", "mon",
    "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "notre", "nos", "votre", "vos", "leur",
    "leurs", "chaque", "tout", "toute", "tous", "toutes", "quelque", "quelques", "plusieurs",
    "certains", "certaines", "aucun", "aucune", "quel", "quelle", "quels", "quelles",
];

const FR_PRONOUNS: &[&str] = &[
    "je", "me", "moi", "tu", "te", "toi", "il", "elle", "lui", "se", "soi", "nous", "vous",
    "ils", "elles", "y", "en", "on", "qui", "que", "quoi", "dont", "lequel", "laquelle", "celui",
    "celle", "ceux", "celles", "ceci", "cela", "ça", "personne", "rien",
];

const FR_PREPOSITIONS: &[&str] = &[
    "à", "de", "dans", "sur", "sous", "par", "pour", "avec", "sans", "chez", "vers", "entre",
    "contre", "depuis", "pendant", "avant", "après", "derrière", "devant", "parmi", "selon",
    "malgré", "près", "autour", "via", "jusqu'à", "d'", "l'", "sauf",
];

const FR_SUBORDINATING: &[&str] = &[
    "que", "si", "quand", "comme", "lorsque", "puisque", "parce", "quoique", "afin", "tandis",
    "dès", "alors", "bien",
];

const FR_COORDINATING: &[&str] = &["et", "ou", "mais", "donc", "or", "ni", "car"];

const FR_ADVERBS: &[&str] = &[
    "ne", "pas", "plus", "moins", "très", "trop", "assez", "beaucoup", "peu", "bien", "mal",
    "aussi", "encore", "déjà", "toujours", "jamais", "souvent", "parfois", "ici", "là",
    "maintenant", "aujourd'hui", "hier", "demain", "puis", "ensuite", "enfin", "alors", "ainsi",
    "surtout", "vraiment", "presque", "seulement", "cependant", "pourtant", "ailleurs",
    "ensemble", "tard", "tôt", "vite", "oui", "non", "peut-être", "notamment", "également",
];

const FR_INTERJECTIONS: &[&str] = &[
    "bonjour", "salut", "merci", "pardon", "ah", "oh", "hé", "bravo", "voilà", "hélas",
];

const FR_NUMBERS: &[&str] = &[
    "zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix",
    "onze", "douze", "treize", "quatorze", "quinze", "seize", "vingt", "trente", "quarante",
    "cinquante", "soixante", "cent", "mille", "million", "millions", "milliard",
];

const FR_ADJECTIVES: &[&str] = &[
    "bon", "bonne", "mauvais", "mauvaise", "grand", "grande", "petit", "petite", "nouveau",
    "nouvelle", "vieux", "vieille", "jeune", "haut", "haute", "bas", "basse", "long", "longue",
    "court", "courte", "premier", "première", "dernier", "dernière", "même", "différent",
    "autre", "autres", "important", "importante", "possible", "difficile", "facile", "clair",
    "libre", "plein", "vide", "fort", "faible", "heureux", "triste", "chaud", "froid", "rapide",
    "lent", "rouge", "bleu", "vert", "jaune", "noir", "blanc", "brun", "beau", "belle",
    "meilleur", "pire", "cher", "chère", "pauvre", "riche", "vrai", "faux", "réel", "principal",
    "local", "entier", "seul", "seule", "mort", "vivant", "lourd", "propre", "sale", "sec",
    "doux", "amer", "énorme", "sûr", "malade", "fatigué", "occupé", "prêt", "célèbre", "moderne",
    "ancien", "étranger", "légal", "correct", "simple", "complexe", "sérieux", "drôle",
    "étrange", "normal", "parfait", "certain", "prochain", "actuel", "récent", "disponible",
];

const FR_VERBS: &[&str] = &[
    "aller", "allé", "faire", "fait", "font", "faisait", "fit", "dire", "dit", "disent",
    "disait", "voir", "voit", "voient", "voyait", "vu", "savoir", "sait", "savent", "savait",
    "su", "vouloir", "veut", "veulent", "voulait", "voulu", "venir", "vient", "viennent",
    "venait", "venu", "prendre", "prend", "prennent", "prenait", "pris", "donner", "donne",
    "donnent", "donnait", "donné", "parler", "parle", "parlent", "parlait", "parlé", "aimer",
    "aime", "aiment", "aimait", "aimé", "habiter", "habite", "habitent", "habitait", "habité",
    "travailler", "travaille", "travaillent", "travaillait", "travaillé", "manger", "mange",
    "mangent", "mangeait", "mangé", "boire", "boit", "boivent", "buvait", "bu", "lire", "lit",
    "lisent", "lisait", "lu", "écrire", "écrit", "écrivent", "écrivait", "acheter", "achète",
    "achètent", "acheté", "vendre", "vend", "vendent", "vendu", "payer", "paie", "paient",
    "payé", "trouver", "trouve", "trouvent", "trouvé", "chercher", "cherche", "cherchent",
    "cherché", "penser", "pense", "pensent", "pensé", "croire", "croit", "croient", "cru",
    "mettre", "met", "mettent", "mis", "passer", "passe", "passent", "passé", "arriver",
    "arrive", "arrivent", "arrivé", "rester", "reste", "restent", "resté", "partir", "part",
    "partent", "parti", "sortir", "sort", "sortent", "sorti", "entrer", "entre", "entrent",
    "entré", "rendre", "rend", "rendent", "rendu", "perdre", "perd", "perdent", "perdu",
    "gagner", "gagne", "gagnent", "gagné", "jouer", "joue", "jouent", "joué", "montrer",
    "montre", "montrent", "montré", "demander", "demande", "demandent", "demandé", "répondre",
    "répond", "répondent", "répondu", "commencer", "commence", "commencent", "commencé",
    "finir", "finit", "finissent", "fini", "terminer", "termine", "terminé", "utiliser",
    "utilise", "utilisent", "utilisé", "créer", "crée", "créent", "créé", "changer", "change",
    "changent", "changé", "recevoir", "reçoit", "reçoivent", "reçu", "envoyer", "envoie",
    "envoient", "envoyé", "apprendre", "apprend", "apprennent", "appris", "comprendre",
    "comprend", "comprennent", "compris", "connaître", "connaît", "connaissent", "connu",
    "vivre", "vit", "vivent", "vécu", "devenir", "devient", "deviennent", "devenu", "offrir",
    "offre", "offrent", "offert", "ouvrir", "ouvre", "ouvrent", "ouvert", "permettre", "permet",
    "permettent", "permis", "proposer", "propose", "proposent", "proposé", "appeler", "appelle",
    "appellent", "appelé", "sembler", "semble", "semblent", "semblé", "servir", "sert",
    "servent", "servi", "suivre", "suit", "suivent", "suivi", "tenir", "tient", "tiennent",
    "tenu", "porter", "porte", "portent", "porté",
];

const FR_COMMON_NOUNS: &[&str] = &[
    "an", "ans", "année", "années", "jour", "jours", "fois", "temps", "homme", "femme", "enfant",
    "enfants", "personne", "personnes", "gens", "famille", "maison", "ville", "pays", "monde",
    "partie", "lieu", "travail", "entreprise", "société", "client", "clients", "produit",
    "produits", "service", "services", "prix", "argent", "compte", "commande", "rapport",
    "données", "information", "informations", "système", "équipe", "projet", "problème",
    "solution", "question", "réponse", "courriel", "téléphone", "adresse", "rue", "numéro",
    "nom", "vie", "eau", "nourriture", "voiture", "livre", "école", "heure", "semaine", "mois",
    "nuit", "matin", "soir", "langue", "mot", "phrase", "texte", "page", "fichier",
    "utilisateur", "utilisateurs", "réseau", "marché", "banque", "paiement", "facture",
    "contrat", "bureau", "agence", "réunion", "message", "livraison", "droit", "forme",
    "manière", "raison", "résultat", "résultats", "niveau", "état", "groupe", "point", "cas",
    "exemple", "chien", "chat", "pain",
];

const FR_SUFFIX_RULES: &[(&str, &str)] = &[
    ("ation", "NOUN"),
    ("ition", "NOUN"),
    ("ance", "NOUN"),
    ("ence", "NOUN"),
    ("able", "ADJ"),
    ("ible", "ADJ"),
    ("isme", "NOUN"),
    ("iste", "NOUN"),
    ("euse", "ADJ"),
    ("tion", "NOUN"),
    ("sion", "NOUN"),
    ("ité", "NOUN"),
    ("eur", "NOUN"),
    ("age", "NOUN"),
    ("eux", "ADJ"),
    ("ive", "ADJ"),
    ("ant", "VERB"),
];

static FRENCH: Lang = Lang {
    code: "fr",
    lexicon: &[
        ("AUX", FR_AUXILIARIES),
        ("DET", FR_DETERMINERS),
        ("PRON", FR_PRONOUNS),
        ("ADP", FR_PREPOSITIONS),
        ("SCONJ", FR_SUBORDINATING),
        ("CCONJ", FR_COORDINATING),
        ("ADV", FR_ADVERBS),
        ("INTJ", FR_INTERJECTIONS),
        ("NUM", FR_NUMBERS),
        ("ADJ", FR_ADJECTIVES),
        ("VERB", FR_VERBS),
    ],
    verbs: FR_VERBS,
    common_nouns: FR_COMMON_NOUNS,
    suffix_rules: FR_SUFFIX_RULES,
    clitics: &["'s"],
    articles: &["le", "la", "les", "un", "une", "des", "l'"],
    copula_forms: &[
        "suis", "es", "est", "sommes", "êtes", "sont", "était", "étaient", "fut", "furent",
        "sera", "seront", "soit", "soient",
    ],
    auxiliaries: FR_AUXILIARIES,
    degree_adverbs: &[
        "très", "trop", "assez", "plutôt", "vraiment", "extrêmement", "particulièrement",
        "si", "fort", "peu",
    ],
    participle_endings: &["é", "ée", "és", "ées", "ie", "ues"],
    gerund_endings: &["ant"],
    finite_verb_endings: &["ait", "aient", "èrent", "era", "eront"],
    plural_endings: &["s", "x"],
    plural_exceptions: &["as", "is", "us", "os", "ais", "ois"],
    capitalises_common_nouns: false,
};

// ---------------------------------------------------------------------------
// German.
// ---------------------------------------------------------------------------

const DE_AUXILIARIES: &[&str] = &[
    "bin", "bist", "ist", "sind", "seid", "war", "warst", "waren", "sei", "seien", "sein",
    "gewesen", "habe", "hast", "hat", "haben", "habt", "hatte", "hatten", "gehabt", "werde",
    "wirst", "wird", "werden", "werdet", "wurde", "wurden", "geworden", "kann", "kannst",
    "können", "könnt", "konnte", "konnten", "muss", "musst", "müssen", "müsst", "musste",
    "mussten", "darf", "dürfen", "durfte", "soll", "sollen", "sollte", "sollten", "will",
    "willst", "wollen", "wollt", "wollte", "wollten", "mag", "mögen", "möchte", "möchten",
];

const DE_DETERMINERS: &[&str] = &[
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "eines",
    "kein", "keine", "keinen", "keinem", "keiner", "dieser", "diese", "dieses", "diesen",
    "diesem", "jener", "jene", "jeder", "jede", "jedes", "jeden", "mein", "meine", "meinen",
    "dein", "deine", "ihr", "ihre", "ihren", "unser", "unsere", "euer", "alle", "allen",
    "aller", "manche", "mancher", "einige", "einigen", "viele", "vielen", "wenige", "solche",
    "welche", "welcher", "welches", "beide", "beiden",
];

const DE_PRONOUNS: &[&str] = &[
    "ich", "mich", "mir", "du", "dich", "dir", "er", "ihn", "ihm", "sie", "es", "wir", "uns",
    "euch", "ihnen", "man", "sich", "wer", "wen", "wem", "wessen", "was", "jemand", "niemand",
    "etwas", "nichts", "alles", "einander",
];

const DE_PREPOSITIONS: &[&str] = &[
    "in", "an", "auf", "aus", "bei", "mit", "nach", "seit", "von", "zu", "über", "unter", "vor",
    "hinter", "neben", "zwischen", "durch", "für", "gegen", "ohne", "um", "bis", "während",
    "wegen", "trotz", "statt", "innerhalb", "außerhalb", "gegenüber", "ab", "am", "im", "zum",
    "zur", "beim", "vom", "ins", "aufs",
];

const DE_PARTICLES: &[&str] = &["nicht"];

const DE_SUBORDINATING: &[&str] = &[
    "dass", "weil", "wenn", "als", "ob", "obwohl", "damit", "bevor", "nachdem", "seitdem",
    "falls", "sodass", "indem", "sobald", "solange", "da",
];

const DE_COORDINATING: &[&str] = &["und", "oder", "aber", "denn", "sondern", "sowie"];

const DE_ADVERBS: &[&str] = &[
    "auch", "noch", "schon", "nur", "immer", "nie", "oft", "sehr", "mehr", "weniger", "hier",
    "dort", "jetzt", "heute", "gestern", "morgen", "bald", "dann", "so", "sogar", "fast",
    "etwa", "vielleicht", "wieder", "zusammen", "gern", "leider", "natürlich", "außerdem",
    "jedoch", "deshalb", "daher", "trotzdem", "erst", "ganz", "ziemlich", "besonders", "kaum",
    "genug", "allerdings", "zunächst", "bereits", "eben", "gerade", "wo", "wie", "warum", "ja",
    "nein",
];

const DE_INTERJECTIONS: &[&str] = &[
    "hallo", "tschüss", "danke", "bitte", "ach", "oh", "hey", "prost", "entschuldigung",
];

const DE_NUMBERS: &[&str] = &[
    "null", "eins", "zwei", "drei", "vier", "fünf", "sechs", "sieben", "acht", "neun", "zehn",
    "elf", "zwölf", "zwanzig", "dreißig", "vierzig", "fünfzig", "hundert", "tausend", "million",
    "millionen", "milliarde",
];

const DE_ADJECTIVES: &[&str] = &[
    "gut", "gute", "guter", "gutes", "guten", "schlecht", "schlechte", "groß", "große",
    "großen", "klein", "kleine", "neu", "neue", "neuen", "alt", "alte", "jung", "junge", "hoch",
    "hohe", "niedrig", "lang", "lange", "kurz", "kurze", "früh", "spät", "richtig", "falsch",
    "gleich", "verschieden", "andere", "anderen", "wichtig", "wichtige", "sicher", "klar",
    "einfach", "schwer", "frei", "voll", "leer", "stark", "schwach", "glücklich", "traurig",
    "heiß", "kalt", "warm", "kühl", "schnell", "langsam", "rot", "blau", "grün", "gelb",
    "schwarz", "weiß", "braun", "schön", "hässlich", "besser", "beste", "billig", "teuer",
    "reich", "arm", "wahr", "echt", "wirklich", "einzige", "tot", "lebendig", "hell", "dunkel",
    "tief", "breit", "eng", "dick", "dünn", "sauber", "schmutzig", "trocken", "nass", "laut",
    "leise", "weich", "scharf", "süß", "bitter", "winzig", "krank", "müde", "beschäftigt",
    "fertig", "bereit", "berühmt", "modern", "fremd", "legal", "korrekt", "komplex",
    "schwierig", "ernst", "lustig", "seltsam", "normal", "perfekt", "nächste", "letzte",
    "aktuelle", "verfügbar", "mehrere",
];

const DE_VERBS: &[&str] = &[
    "gehen", "geht", "ging", "gegangen", "kommen", "kommt", "kam", "gekommen", "machen",
    "macht", "machte", "gemacht", "sagen", "sagt", "sagte", "gesagt", "geben", "gibt", "gab",
    "gegeben", "nehmen", "nimmt", "nahm", "genommen", "sehen", "sieht", "sah", "gesehen",
    "lassen", "lässt", "ließ", "gelassen", "stehen", "steht", "stand", "gestanden", "finden",
    "findet", "fand", "gefunden", "bleiben", "bleibt", "blieb", "geblieben", "liegen", "liegt",
    "lag", "gelegen", "heißen", "heißt", "hieß", "denken", "denkt", "dachte", "gedacht",
    "wissen", "weiß", "wusste", "gewusst", "sprechen", "spricht", "sprach", "gesprochen",
    "arbeiten", "arbeitet", "arbeitete", "gearbeitet", "wohnen", "wohnt", "wohnte", "gewohnt",
    "leben", "lebt", "lebte", "gelebt", "fahren", "fährt", "fuhr", "gefahren", "laufen",
    "läuft", "lief", "gelaufen", "essen", "isst", "gegessen", "trinken", "trinkt", "trank",
    "getrunken", "kaufen", "kauft", "kaufte", "gekauft", "verkaufen", "verkauft", "zahlen",
    "zahlt", "bezahlen", "bezahlt", "schreiben", "schreibt", "schrieb", "geschrieben", "lesen",
    "liest", "las", "gelesen", "hören", "hört", "hörte", "gehört", "spielen", "spielt",
    "spielte", "gespielt", "lernen", "lernt", "lernte", "gelernt", "studieren", "studiert",
    "brauchen", "braucht", "brauchte", "gebraucht", "suchen", "sucht", "suchte", "gesucht",
    "zeigen", "zeigt", "zeigte", "gezeigt", "fragen", "fragt", "fragte", "gefragt",
    "antworten", "antwortet", "beginnen", "beginnt", "begann", "begonnen", "enden", "endet",
    "bringen", "bringt", "brachte", "gebracht", "halten", "hält", "hielt", "gehalten",
    "setzen", "setzt", "stellen", "stellt", "legen", "legt", "bekommen", "bekommt", "erhalten",
    "erhält", "verstehen", "versteht", "verstand", "verstanden", "gehören", "benutzen",
    "benutzt", "nutzen", "nutzt", "verwenden", "verwendet", "erstellen", "erstellt", "ändern",
    "ändert", "prüfen", "prüft", "senden", "sendet", "schicken", "schickt", "melden", "meldet",
    "bieten", "bietet", "scheinen", "scheint", "glauben", "glaubt", "meinen", "meint",
];

const DE_COMMON_NOUNS: &[&str] = &[
    "jahr", "jahre", "jahren", "tag", "tage", "tagen", "mal", "zeit", "mann", "frau", "kind",
    "kinder", "person", "personen", "leute", "familie", "haus", "stadt", "land", "welt", "teil",
    "ort", "arbeit", "unternehmen", "firma", "kunde", "kunden", "produkt", "produkte",
    "dienst", "preis", "geld", "konto", "bestellung", "bericht", "daten", "information",
    "informationen", "system", "team", "projekt", "problem", "lösung", "frage", "antwort",
    "mail", "telefon", "adresse", "straße", "nummer", "name", "leben", "wasser", "essen",
    "auto", "buch", "schule", "stunde", "woche", "monat", "nacht", "morgen", "abend",
    "sprache", "wort", "satz", "text", "seite", "datei", "benutzer", "netz", "markt", "bank",
    "zahlung", "rechnung", "vertrag", "büro", "filiale", "sitzung", "nachricht", "lieferung",
    "recht", "form", "weise", "grund", "ergebnis", "ebene", "zustand", "gruppe", "punkt",
    "fall", "beispiel", "hund", "katze", "brot",
];

const DE_SUFFIX_RULES: &[(&str, &str)] = &[
    ("schaft", "NOUN"),
    ("ierung", "NOUN"),
    ("heit", "NOUN"),
    ("keit", "NOUN"),
    ("ment", "NOUN"),
    ("chen", "NOUN"),
    ("lein", "NOUN"),
    ("lich", "ADJ"),
    ("isch", "ADJ"),
    ("haft", "ADJ"),
    ("voll", "ADJ"),
    ("ieren", "VERB"),
    ("iert", "VERB"),
    ("ung", "NOUN"),
    ("tion", "NOUN"),
    ("tät", "NOUN"),
    ("nis", "NOUN"),
    ("bar", "ADJ"),
    ("sam", "ADJ"),
    ("los", "ADJ"),
    ("ig", "ADJ"),
];

static GERMAN: Lang = Lang {
    code: "de",
    lexicon: &[
        ("AUX", DE_AUXILIARIES),
        ("DET", DE_DETERMINERS),
        ("PRON", DE_PRONOUNS),
        ("ADP", DE_PREPOSITIONS),
        ("PART", DE_PARTICLES),
        ("SCONJ", DE_SUBORDINATING),
        ("CCONJ", DE_COORDINATING),
        ("ADV", DE_ADVERBS),
        ("INTJ", DE_INTERJECTIONS),
        ("NUM", DE_NUMBERS),
        ("ADJ", DE_ADJECTIVES),
        ("VERB", DE_VERBS),
    ],
    verbs: DE_VERBS,
    common_nouns: DE_COMMON_NOUNS,
    suffix_rules: DE_SUFFIX_RULES,
    clitics: &[],
    articles: &[
        "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer",
        "eines",
    ],
    copula_forms: &[
        "bin", "bist", "ist", "sind", "seid", "war", "warst", "waren", "sei", "wird", "werden",
        "wurde", "wurden",
    ],
    auxiliaries: DE_AUXILIARIES,
    degree_adverbs: &[
        "sehr", "zu", "ziemlich", "recht", "besonders", "äußerst", "extrem", "wirklich",
        "höchst", "kaum",
    ],
    participle_endings: &["en", "et", "t"],
    gerund_endings: &["end"],
    finite_verb_endings: &["te", "ten", "tet"],
    plural_endings: &[],
    plural_exceptions: &[],
    // German writes every noun with a capital, so a capital says nothing about
    // whether one word of a sentence names one particular thing.
    capitalises_common_nouns: true,
};

// ---------------------------------------------------------------------------
// Italian.
// ---------------------------------------------------------------------------

const IT_AUXILIARIES: &[&str] = &[
    "sono", "sei", "è", "siamo", "siete", "era", "erano", "fu", "furono", "sarà", "saranno",
    "sia", "siano", "essere", "stato", "stata", "ho", "hai", "ha", "abbiamo", "avete", "hanno",
    "aveva", "avevano", "ebbe", "avrà", "avere", "avuto", "posso", "può", "possono", "poteva",
    "deve", "devono", "doveva", "sto", "stai", "sta", "stanno", "stava",
];

const IT_DETERMINERS: &[&str] = &[
    "il", "lo", "la", "i", "gli", "le", "un", "uno", "una", "dei", "degli", "delle", "del",
    "dello", "della", "questo", "questa", "questi", "queste", "quel", "quello", "quella",
    "quei", "quegli", "quelle", "mio", "mia", "miei", "mie", "tuo", "tua", "suo", "sua",
    "suoi", "sue", "nostro", "nostra", "vostro", "loro", "ogni", "qualche", "alcuni", "alcune",
    "molti", "molte", "pochi", "poche", "tutti", "tutte", "tutto", "tutta", "altro", "altra",
    "altri", "altre", "qualsiasi", "quale", "quali",
];

const IT_PRONOUNS: &[&str] = &[
    "io", "me", "mi", "tu", "te", "ti", "lui", "lei", "gli", "si", "sé", "noi", "ci", "voi",
    "vi", "ne", "chi", "che", "cui", "qualcuno", "nessuno", "qualcosa", "niente", "nulla",
    "ciò",
];

const IT_PREPOSITIONS: &[&str] = &[
    "a", "di", "da", "in", "con", "su", "per", "tra", "fra", "al", "allo", "alla", "ai",
    "agli", "alle", "dal", "dalla", "nel", "nella", "nei", "negli", "sul", "sulla", "col",
    "senza", "dopo", "prima", "durante", "verso", "contro", "sopra", "sotto", "dentro",
    "fuori", "presso", "secondo", "oltre", "attraverso", "mediante",
];

const IT_SUBORDINATING: &[&str] = &[
    "che", "se", "perché", "quando", "come", "mentre", "sebbene", "benché", "poiché",
    "affinché", "finché", "qualora",
];

const IT_COORDINATING: &[&str] = &["e", "ed", "o", "oppure", "ma", "però", "né", "anzi"];

const IT_ADVERBS: &[&str] = &[
    "non", "sì", "già", "ancora", "sempre", "mai", "spesso", "molto", "più", "meno", "poco",
    "troppo", "abbastanza", "quasi", "solo", "soltanto", "appena", "forse", "qui", "qua", "lì",
    "là", "ora", "adesso", "oggi", "ieri", "domani", "presto", "tardi", "bene", "male", "così",
    "anche", "inoltre", "tuttavia", "perciò", "insieme", "davvero", "proprio", "certamente",
    "specialmente", "quindi", "dunque",
];

const IT_INTERJECTIONS: &[&str] = &[
    "ciao", "salve", "grazie", "prego", "scusa", "ehi", "oh", "ah", "bravo", "ecco",
];

const IT_NUMBERS: &[&str] = &[
    "zero", "uno", "due", "tre", "quattro", "cinque", "sei", "sette", "otto", "nove", "dieci",
    "undici", "dodici", "tredici", "venti", "trenta", "quaranta", "cinquanta", "sessanta",
    "cento", "mille", "milione", "milioni", "miliardo",
];

const IT_ADJECTIVES: &[&str] = &[
    "buono", "buona", "buoni", "buone", "cattivo", "grande", "grandi", "piccolo", "piccola",
    "nuovo", "nuova", "nuovi", "vecchio", "giovane", "alto", "basso", "lungo", "corto",
    "primo", "prima", "ultimo", "ultima", "stesso", "diverso", "importante", "possibile",
    "difficile", "facile", "chiaro", "libero", "pieno", "vuoto", "forte", "debole", "felice",
    "triste", "caldo", "freddo", "veloce", "lento", "rosso", "blu", "verde", "giallo", "nero",
    "bianco", "marrone", "bello", "bella", "brutto", "migliore", "peggiore", "caro", "povero",
    "ricco", "vero", "falso", "reale", "principale", "locale", "intero", "unico", "morto",
    "vivo", "pesante", "pulito", "sporco", "secco", "dolce", "amaro", "enorme", "sicuro",
    "malato", "stanco", "occupato", "pronto", "famoso", "moderno", "antico", "straniero",
    "legale", "corretto", "semplice", "complesso", "serio", "divertente", "strano", "normale",
    "perfetto", "certo", "prossimo", "scorso", "attuale", "recente", "disponibile",
];

const IT_VERBS: &[&str] = &[
    "andare", "va", "vanno", "andava", "andato", "fare", "fa", "fanno", "faceva", "fatto",
    "dire", "dice", "dicono", "diceva", "detto", "vedere", "vede", "vedono", "vedeva", "visto",
    "sapere", "sa", "sanno", "sapeva", "saputo", "volere", "vuole", "vogliono", "voleva",
    "voluto", "venire", "viene", "vengono", "veniva", "venuto", "prendere", "prende",
    "prendono", "preso", "dare", "dà", "danno", "dava", "dato", "parlare", "parla", "parlano",
    "parlava", "parlato", "amare", "ama", "amano", "amato", "abitare", "abita", "abitano",
    "abitava", "abitato", "vivere", "vive", "vivono", "viveva", "vissuto", "lavorare",
    "lavora", "lavorano", "lavorava", "lavorato", "mangiare", "mangia", "mangiano",
    "mangiava", "mangiato", "bere", "beve", "bevono", "bevuto", "leggere", "legge", "leggono",
    "letto", "scrivere", "scrive", "scrivono", "scritto", "comprare", "compra", "comprano",
    "comprato", "vendere", "vende", "vendono", "venduto", "pagare", "paga", "pagano", "pagato",
    "trovare", "trova", "trovano", "trovato", "cercare", "cerca", "cercano", "cercato",
    "pensare", "pensa", "pensano", "pensato", "credere", "crede", "credono", "creduto",
    "mettere", "mette", "mettono", "messo", "passare", "passa", "passano", "passato",
    "arrivare", "arriva", "arrivano", "arrivato", "restare", "resta", "restano", "restato",
    "partire", "parte", "partono", "partito", "uscire", "esce", "escono", "uscito", "entrare",
    "entra", "entrano", "entrato", "perdere", "perde", "perdono", "perso", "vincere", "vince",
    "vincono", "vinto", "giocare", "gioca", "giocano", "giocato", "mostrare", "mostra",
    "mostrano", "mostrato", "chiedere", "chiede", "chiedono", "chiesto", "rispondere",
    "risponde", "rispondono", "risposto", "cominciare", "comincia", "cominciano", "cominciato",
    "finire", "finisce", "finiscono", "finito", "usare", "usa", "usano", "usato", "creare",
    "crea", "creano", "creato", "cambiare", "cambia", "cambiano", "cambiato", "ricevere",
    "riceve", "ricevono", "ricevuto", "inviare", "invia", "inviano", "inviato", "imparare",
    "impara", "imparano", "imparato", "capire", "capisce", "capiscono", "capito", "conoscere",
    "conosce", "conoscono", "conosciuto", "diventare", "diventa", "diventano", "diventato",
    "offrire", "offre", "offrono", "offerto", "aprire", "apre", "aprono", "aperto",
    "permettere", "permette", "permettono", "permesso", "chiamare", "chiama", "chiamano",
    "chiamato", "sembrare", "sembra", "sembrano", "sembrato", "servire", "serve", "servono",
    "servito", "seguire", "segue", "seguono", "seguito", "tenere", "tiene", "tengono",
    "tenuto", "portare", "porta", "portano", "portato",
];

const IT_COMMON_NOUNS: &[&str] = &[
    "anno", "anni", "giorno", "giorni", "volta", "volte", "tempo", "uomo", "donna", "bambino",
    "bambini", "persona", "persone", "gente", "famiglia", "casa", "città", "paese", "mondo",
    "parte", "luogo", "lavoro", "azienda", "società", "cliente", "clienti", "prodotto",
    "prodotti", "servizio", "servizi", "prezzo", "denaro", "conto", "ordine", "rapporto",
    "dati", "informazione", "informazioni", "sistema", "squadra", "progetto", "problema",
    "soluzione", "domanda", "risposta", "posta", "telefono", "indirizzo", "via", "numero",
    "nome", "vita", "acqua", "cibo", "auto", "libro", "scuola", "ora", "settimana", "mese",
    "notte", "mattina", "sera", "lingua", "parola", "frase", "testo", "pagina", "file",
    "utente", "utenti", "rete", "mercato", "banca", "pagamento", "fattura", "contratto",
    "ufficio", "filiale", "riunione", "messaggio", "consegna", "diritto", "forma", "modo",
    "motivo", "risultato", "risultati", "livello", "stato", "gruppo", "punto", "caso",
    "esempio", "cane", "gatto", "pane",
];

const IT_SUFFIX_RULES: &[(&str, &str)] = &[
    ("mente", "ADV"),
    ("zione", "NOUN"),
    ("sione", "NOUN"),
    ("mento", "NOUN"),
    ("abile", "ADJ"),
    ("ibile", "ADJ"),
    ("ando", "VERB"),
    ("endo", "VERB"),
    ("ezza", "NOUN"),
    ("anza", "NOUN"),
    ("enza", "NOUN"),
    ("ismo", "NOUN"),
    ("ista", "NOUN"),
    ("oso", "ADJ"),
    ("osa", "ADJ"),
    ("ivo", "ADJ"),
    ("iva", "ADJ"),
    ("ato", "VERB"),
    ("ito", "VERB"),
    ("uto", "VERB"),
    ("tà", "NOUN"),
];

static ITALIAN: Lang = Lang {
    code: "it",
    lexicon: &[
        ("AUX", IT_AUXILIARIES),
        ("DET", IT_DETERMINERS),
        ("PRON", IT_PRONOUNS),
        ("ADP", IT_PREPOSITIONS),
        ("SCONJ", IT_SUBORDINATING),
        ("CCONJ", IT_COORDINATING),
        ("ADV", IT_ADVERBS),
        ("INTJ", IT_INTERJECTIONS),
        ("NUM", IT_NUMBERS),
        ("ADJ", IT_ADJECTIVES),
        ("VERB", IT_VERBS),
    ],
    verbs: IT_VERBS,
    common_nouns: IT_COMMON_NOUNS,
    suffix_rules: IT_SUFFIX_RULES,
    clitics: &[],
    articles: &["il", "lo", "la", "i", "gli", "le", "un", "uno", "una"],
    copula_forms: &[
        "sono", "sei", "è", "siamo", "siete", "era", "erano", "fu", "furono", "sarà",
        "saranno", "sia", "sto", "sta", "stanno", "stava",
    ],
    auxiliaries: IT_AUXILIARIES,
    degree_adverbs: &[
        "molto", "troppo", "abbastanza", "piuttosto", "davvero", "estremamente",
        "particolarmente", "assai", "poco", "così",
    ],
    participle_endings: &["ato", "ito", "uto"],
    gerund_endings: &["ando", "endo"],
    finite_verb_endings: &["ava", "avano", "ò", "arono", "irono", "erà"],
    plural_endings: &[],
    plural_exceptions: &[],
    capitalises_common_nouns: false,
};

// ---------------------------------------------------------------------------
// Portuguese.
// ---------------------------------------------------------------------------

const PT_AUXILIARIES: &[&str] = &[
    "sou", "és", "é", "somos", "são", "era", "eram", "foi", "foram", "será", "serão", "seja",
    "sejam", "ser", "sido", "estou", "está", "estamos", "estão", "estava", "estavam", "esteve",
    "estiveram", "estar", "tenho", "tem", "temos", "têm", "tinha", "tinham", "teve", "tiveram",
    "terá", "ter", "tido", "vou", "vai", "vão", "ia", "iam", "posso", "pode", "podem", "podia",
    "deve", "devem", "devia",
];

const PT_DETERMINERS: &[&str] = &[
    "o", "a", "os", "as", "um", "uma", "uns", "umas", "este", "esta", "estes", "estas", "esse",
    "essa", "aquele", "aquela", "meu", "minha", "meus", "minhas", "teu", "seu", "sua", "seus",
    "suas", "nosso", "nossa", "cada", "todo", "toda", "todos", "todas", "algum", "alguma",
    "nenhum", "nenhuma", "outro", "outra", "outros", "outras", "muito", "muita", "muitos",
    "muitas", "pouco", "poucos", "vários", "várias", "qualquer", "ambos", "qual", "quais",
    "cujo", "cuja",
];

const PT_PRONOUNS: &[&str] = &[
    "eu", "me", "mim", "comigo", "tu", "te", "ti", "você", "vocês", "ele", "ela", "lhe", "se",
    "si", "nós", "nos", "eles", "elas", "lhes", "quem", "que", "alguém", "ninguém", "algo",
    "nada", "tudo", "isto", "isso", "aquilo",
];

const PT_PREPOSITIONS: &[&str] = &[
    "a", "ante", "após", "até", "com", "contra", "de", "desde", "em", "entre", "para",
    "perante", "por", "sem", "sob", "sobre", "do", "da", "dos", "das", "no", "na", "nos",
    "nas", "ao", "aos", "à", "às", "pelo", "pela", "num", "numa", "durante", "mediante",
];

const PT_SUBORDINATING: &[&str] = &[
    "que", "se", "porque", "embora", "quando", "como", "enquanto", "caso", "pois", "conforme",
    "logo", "desde",
];

const PT_COORDINATING: &[&str] = &["e", "ou", "mas", "nem", "porém", "contudo", "todavia", "portanto"];

const PT_ADVERBS: &[&str] = &[
    "não", "sim", "já", "ainda", "sempre", "nunca", "jamais", "também", "muito", "mais",
    "menos", "pouco", "bastante", "demais", "quase", "só", "somente", "apenas", "talvez",
    "aqui", "ali", "lá", "aí", "agora", "antes", "depois", "logo", "hoje", "ontem", "amanhã",
    "cedo", "tarde", "bem", "mal", "assim", "além", "então", "inclusive", "juntos",
    "realmente", "principalmente", "atualmente", "finalmente",
];

const PT_INTERJECTIONS: &[&str] = &[
    "olá", "oi", "tchau", "obrigado", "obrigada", "desculpa", "ei", "ah", "oh", "viva",
];

const PT_NUMBERS: &[&str] = &[
    "zero", "um", "uma", "dois", "duas", "três", "quatro", "cinco", "seis", "sete", "oito",
    "nove", "dez", "onze", "doze", "treze", "vinte", "trinta", "quarenta", "cinquenta",
    "sessenta", "cem", "cento", "mil", "milhão", "milhões", "bilhão",
];

const PT_ADJECTIVES: &[&str] = &[
    "bom", "boa", "bons", "boas", "mau", "má", "grande", "grandes", "pequeno", "pequena",
    "novo", "nova", "novos", "velho", "jovem", "alto", "baixo", "longo", "curto", "primeiro",
    "primeira", "último", "última", "mesmo", "mesma", "diferente", "importante", "possível",
    "difícil", "fácil", "claro", "livre", "cheio", "vazio", "forte", "fraco", "feliz",
    "triste", "quente", "frio", "rápido", "lento", "vermelho", "azul", "verde", "amarelo",
    "preto", "branco", "marrom", "bonito", "bonita", "feio", "melhor", "pior", "caro",
    "barato", "rico", "pobre", "verdadeiro", "falso", "real", "principal", "local", "inteiro",
    "único", "morto", "vivo", "pesado", "limpo", "sujo", "seco", "doce", "amargo", "enorme",
    "seguro", "doente", "cansado", "ocupado", "pronto", "famoso", "moderno", "antigo",
    "estrangeiro", "legal", "correto", "simples", "complexo", "sério", "engraçado",
    "estranho", "normal", "perfeito", "certo", "próximo", "passado", "atual", "recente",
    "disponível",
];

const PT_VERBS: &[&str] = &[
    "ir", "vai", "vão", "ido", "fazer", "faz", "fazem", "fazia", "fez", "feito", "dizer",
    "diz", "dizem", "disse", "dito", "ver", "vê", "veem", "via", "viu", "visto", "saber",
    "sabe", "sabem", "sabia", "soube", "sabido", "querer", "quer", "querem", "queria", "quis",
    "querido", "vir", "vem", "vêm", "vinha", "veio", "vindo", "dar", "dá", "dão", "dava",
    "deu", "dado", "falar", "fala", "falam", "falava", "falou", "falado", "amar", "ama",
    "amam", "amou", "morar", "mora", "moram", "morava", "morou", "morado", "viver", "vive",
    "vivem", "vivia", "viveu", "vivido", "trabalhar", "trabalha", "trabalham", "trabalhava",
    "trabalhou", "trabalhado", "comer", "come", "comem", "comia", "comeu", "comido", "beber",
    "bebe", "bebem", "bebeu", "bebido", "ler", "lê", "leem", "lia", "leu", "lido",
    "escrever", "escreve", "escrevem", "escreveu", "escrito", "comprar", "compra", "compram",
    "comprou", "comprado", "vender", "vende", "vendem", "vendeu", "vendido", "pagar", "paga",
    "pagam", "pagou", "pago", "encontrar", "encontra", "encontram", "encontrou",
    "encontrado", "procurar", "procura", "procuram", "procurou", "pensar", "pensa", "pensam",
    "pensou", "pensado", "acreditar", "acredita", "acreditam", "acreditou", "colocar",
    "coloca", "colocam", "colocou", "passar", "passa", "passam", "passou", "passado",
    "chegar", "chega", "chegam", "chegou", "chegado", "ficar", "fica", "ficam", "ficou",
    "sair", "sai", "saem", "saiu", "saído", "entrar", "entra", "entram", "entrou", "entrado",
    "perder", "perde", "perdem", "perdeu", "perdido", "ganhar", "ganha", "ganham", "ganhou",
    "ganho", "jogar", "joga", "jogam", "jogou", "mostrar", "mostra", "mostram", "mostrou",
    "mostrado", "perguntar", "pergunta", "perguntam", "perguntou", "responder", "responde",
    "respondem", "respondeu", "respondido", "começar", "começa", "começam", "começou",
    "terminar", "termina", "terminam", "terminou", "terminado", "usar", "usa", "usam",
    "usou", "usado", "criar", "cria", "criam", "criou", "criado", "mudar", "muda", "mudam",
    "mudou", "mudado", "receber", "recebe", "recebem", "recebeu", "recebido", "enviar",
    "envia", "enviam", "enviou", "enviado", "aprender", "aprende", "aprendem", "aprendeu",
    "aprendido", "entender", "entende", "entendem", "entendeu", "entendido", "conhecer",
    "conhece", "conhecem", "conheceu", "conhecido", "oferecer", "oferece", "oferecem",
    "ofereceu", "oferecido", "abrir", "abre", "abrem", "abriu", "aberto", "permitir",
    "permite", "permitem", "permitiu", "permitido", "chamar", "chama", "chamam", "chamou",
    "chamado", "parecer", "parece", "parecem", "pareceu", "servir", "serve", "servem",
    "serviu", "servido", "seguir", "segue", "seguem", "seguiu", "seguido", "levar", "leva",
    "levam", "levou", "levado", "trazer", "traz", "trazem", "trouxe", "trazido",
];

const PT_COMMON_NOUNS: &[&str] = &[
    "ano", "anos", "dia", "dias", "vez", "vezes", "tempo", "homem", "mulher", "criança",
    "crianças", "pessoa", "pessoas", "gente", "família", "casa", "cidade", "país", "mundo",
    "parte", "lugar", "trabalho", "empresa", "cliente", "clientes", "produto", "produtos",
    "serviço", "serviços", "preço", "dinheiro", "conta", "pedido", "relatório", "dados",
    "informação", "informações", "sistema", "equipe", "projeto", "problema", "solução",
    "pergunta", "resposta", "correio", "telefone", "endereço", "rua", "número", "nome",
    "vida", "água", "comida", "carro", "livro", "escola", "hora", "semana", "mês", "noite",
    "manhã", "tarde", "língua", "palavra", "frase", "texto", "página", "arquivo", "usuário",
    "usuários", "rede", "mercado", "banco", "pagamento", "fatura", "contrato", "escritório",
    "filial", "reunião", "mensagem", "entrega", "direito", "forma", "maneira", "razão",
    "resultado", "resultados", "nível", "estado", "grupo", "ponto", "caso", "exemplo",
    "cachorro", "gato", "pão",
];

const PT_SUFFIX_RULES: &[(&str, &str)] = &[
    ("mente", "ADV"),
    ("mento", "NOUN"),
    ("dade", "NOUN"),
    ("ância", "NOUN"),
    ("ência", "NOUN"),
    ("ável", "ADJ"),
    ("ível", "ADJ"),
    ("agem", "NOUN"),
    ("ando", "VERB"),
    ("endo", "VERB"),
    ("indo", "VERB"),
    ("ção", "NOUN"),
    ("são", "NOUN"),
    ("eza", "NOUN"),
    ("ismo", "NOUN"),
    ("ista", "NOUN"),
    ("ura", "NOUN"),
    ("oso", "ADJ"),
    ("osa", "ADJ"),
    ("ivo", "ADJ"),
    ("iva", "ADJ"),
    ("ado", "VERB"),
    ("ido", "VERB"),
];

static PORTUGUESE: Lang = Lang {
    code: "pt",
    lexicon: &[
        ("AUX", PT_AUXILIARIES),
        ("DET", PT_DETERMINERS),
        ("PRON", PT_PRONOUNS),
        ("ADP", PT_PREPOSITIONS),
        ("SCONJ", PT_SUBORDINATING),
        ("CCONJ", PT_COORDINATING),
        ("ADV", PT_ADVERBS),
        ("INTJ", PT_INTERJECTIONS),
        ("NUM", PT_NUMBERS),
        ("ADJ", PT_ADJECTIVES),
        ("VERB", PT_VERBS),
    ],
    verbs: PT_VERBS,
    common_nouns: PT_COMMON_NOUNS,
    suffix_rules: PT_SUFFIX_RULES,
    clitics: &[],
    articles: &["o", "a", "os", "as", "um", "uma", "uns", "umas"],
    copula_forms: &[
        "sou", "és", "é", "somos", "são", "era", "eram", "foi", "foram", "será", "serão",
        "seja", "estou", "está", "estamos", "estão", "estava", "estavam", "esteve",
        "estiveram",
    ],
    auxiliaries: PT_AUXILIARIES,
    degree_adverbs: &[
        "muito", "demais", "bastante", "bem", "realmente", "extremamente",
        "particularmente", "tão", "pouco", "especialmente",
    ],
    participle_endings: &["ado", "ido"],
    gerund_endings: &["ando", "endo", "indo"],
    finite_verb_endings: &["ava", "avam", "ia", "iam", "ou", "aram", "eram"],
    plural_endings: &["s"],
    plural_exceptions: &["ês", "ús", "ís"],
    capitalises_common_nouns: false,
};
