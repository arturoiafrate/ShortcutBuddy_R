use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Lang {
    Italian,
    English,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);
static EN: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

pub(crate) fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::English, Ordering::Relaxed);
}

pub(crate) fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Translates a fixed Italian UI string; unknown strings fall back to Italian.
pub(crate) fn t(text: &'static str) -> &'static str {
    translate(text, is_english())
}

fn translate(text: &'static str, english: bool) -> &'static str {
    if !english {
        return text;
    }
    EN.get_or_init(|| {
        let mut map = HashMap::with_capacity(EN_PAIRS.len());
        for (it, en) in EN_PAIRS {
            map.insert(*it, *en);
        }
        map
    })
    .get(text)
    .copied()
    .unwrap_or(text)
}

/// Translates a `{}`-placeholder template and substitutes the arguments in order.
pub(crate) fn tf(template: &'static str, args: &[String]) -> String {
    let parts: Vec<&str> = t(template).split("{}").collect();
    let mut out = String::from(parts.first().copied().unwrap_or_default());
    for (index, part) in parts.iter().skip(1).enumerate() {
        if let Some(arg) = args.get(index) {
            out.push_str(arg);
        }
        out.push_str(part);
    }
    out
}

const EN_PAIRS: &[(&str, &str)] = &[
    // Tray and window titles
    ("Modifica catalogo\0", "Edit catalog\0"),
    ("Impostazioni…\0", "Settings…\0"),
    ("Esci\0", "Exit\0"),
    ("{} cattura · {}", "{} capture · {}"),
    ("Disabilita", "Disable"),
    ("Abilita", "Enable"),
    ("Pausa/riprendi promemoria", "Pause/resume reminder"),
    ("Apri Buddyclip", "Open Buddyclip"),
    (
        "Attiva/disattiva cattura Buddyclip",
        "Toggle Buddyclip capture",
    ),
    (
        "Salvataggio non riuscito. L’impostazione è rimasta al valore precedente.",
        "Saving failed. The setting kept its previous value.",
    ),
    ("Controllo aggiornamenti in corso…", "Checking for updates…"),
    (
        "ShortcutBuddy è aggiornato.",
        "ShortcutBuddy is up to date.",
    ),
    (
        "Non è ancora disponibile una release.",
        "No release is available yet.",
    ),
    ("È disponibile la versione {}.", "Version {} is available."),
    (
        "Controllo aggiornamenti non riuscito. Riprova più tardi.",
        "Update check failed. Try again later.",
    ),
    // Hotkey recording
    (
        "Combinazione già usata da «{}».",
        "Combination already used by “{}”.",
    ),
    (
        "Serve almeno un modificatore: Ctrl, Alt o Shift.",
        "At least one modifier is required: Ctrl, Alt or Shift.",
    ),
    (
        "Tasto non supportato per un tasto globale.",
        "Key not supported for a global hotkey.",
    ),
    (
        "Combinazione non valida: premi un modificatore e un tasto.",
        "Invalid combination: press a modifier and a key.",
    ),
    (
        "Premi Ctrl, Alt o Shift più un tasto. Esc annulla.",
        "Press Ctrl, Alt or Shift plus a key. Esc cancels.",
    ),
    (
        "Tasto non supportato; premi Esc per annullare.",
        "Key not supported; press Esc to cancel.",
    ),
    (
        "Tasto non supportato; premi Esc per annullare",
        "Key not supported; press Esc to cancel",
    ),
    (
        "Combinazione aggiornata. La vecchia non è più attiva.",
        "Combination updated. The old one is no longer active.",
    ),
    // Limit confirmation dialog
    ("Ridurre la conservazione?", "Reduce retention?"),
    (
        "Ridurre il numero massimo di voci?",
        "Reduce the maximum entry count?",
    ),
    ("Ridurre la dimensione massima?", "Reduce the maximum size?"),
    ("la conservazione", "the retention"),
    ("il numero massimo di voci", "the maximum entry count"),
    ("la dimensione massima", "the maximum size"),
    (
        "Riducendo {} da {} a {} verrà eliminata 1 voce non fissata. Le voci fissate non vengono toccate.",
        "Reducing {} from {} to {} will remove 1 unpinned entry. Pinned entries are never touched.",
    ),
    (
        "Riducendo {} da {} a {} verranno eliminate {} voci non fissate. Le voci fissate non vengono toccate.",
        "Reducing {} from {} to {} will remove {} unpinned entries. Pinned entries are never touched.",
    ),
    ("voce", "entry"),
    ("voci", "entries"),
    ("fissata", "pinned"),
    ("fissate", "pinned"),
    ("Cronologia: {} · {} · {}", "History: {} · {} · {}"),
    ("giorno", "day"),
    ("giorni", "days"),
    ("snippet", "snippets"),
    (
        "Il nuovo limite non elimina voci, ma le voci fissate occupano già più del limite consentito.",
        "The new limit removes no entries, but pinned entries already exceed the allowed limit.",
    ),
    (
        "Le voci fissate superano già il nuovo limite: restano tutte e le nuove catture vengono ignorate finché non ne sblocchi o elimini alcune.",
        "Pinned entries already exceed the new limit: they all remain, and new captures are ignored until you unpin or delete some.",
    ),
    ("Applica e riduci", "Apply and reduce"),
    // Exclusions
    ("Scorciatoie escluse", "Excluded shortcuts"),
    ("Esclusi da Buddyclip", "Excluded from Buddyclip"),
    (
        "Inserisci il nome di un eseguibile, per esempio app.exe.",
        "Enter an executable name, for example app.exe.",
    ),
    (
        "Inserisci solo il nome del file, senza percorso.",
        "Enter only the file name, without a path.",
    ),
    (
        "Il nome deve terminare con .exe.",
        "The name must end with .exe.",
    ),
    (
        "Il nome dell’eseguibile è troppo lungo.",
        "The executable name is too long.",
    ),
    ("Nome eseguibile non valido.", "Invalid executable name."),
    (
        "Applicazione già presente nell’elenco.",
        "Application is already in the list.",
    ),
    // File dialogs
    ("Scegli eseguibile", "Choose executable"),
    (
        "Eseguibili Windows\0*.exe\0Tutti i file\0*.*\0\0",
        "Windows executables\0*.exe\0All files\0*.*\0\0",
    ),
    ("Carica icona", "Load icon"),
    (
        "Icone PNG o ICO\0*.png;*.ico\0Tutti i file\0*.*\0\0",
        "PNG or ICO icons\0*.png;*.ico\0All files\0*.*\0\0",
    ),
    ("Esporta backup snippet", "Export snippet backup"),
    (
        "Backup snippet ShortcutBuddy\0*.json\0Tutti i file\0*.*\0\0",
        "ShortcutBuddy snippet backup\0*.json\0All files\0*.*\0\0",
    ),
    ("Esporta snippet in ZIP", "Export snippets to ZIP"),
    (
        "Archivio ZIP\0*.zip\0Tutti i file\0*.*\0\0",
        "ZIP archive\0*.zip\0All files\0*.*\0\0",
    ),
    ("Importa backup snippet", "Import snippet backup"),
    // Picker and links
    (
        "Impossibile avviare la selezione della finestra.",
        "Could not start the window picker.",
    ),
    (
        "Impossibile mostrare l’avviso di selezione.",
        "Could not show the picker prompt.",
    ),
    (
        "Impossibile rilevare l’eseguibile della finestra selezionata.",
        "Could not detect the executable of the selected window.",
    ),
    (
        "Impossibile aprire la cartella dati.",
        "Could not open the data folder.",
    ),
    (
        "Impossibile aprire il collegamento.",
        "Could not open the link.",
    ),
    // Snippet transfer
    (
        "Impossibile leggere gli snippet salvati.",
        "Could not read the saved snippets.",
    ),
    ("Backup creato: {} snippet.", "Backup created: {} snippets."),
    (
        "Archivio ZIP creato: {} file di testo.",
        "ZIP archive created: {} text files.",
    ),
    (
        "Il backup non contiene snippet.",
        "The backup contains no snippets.",
    ),
    (
        "Nessun nuovo snippet: {} già presenti.",
        "No new snippets: {} already present.",
    ),
    (
        "Snippet importati: {}. Già presenti saltati: {}.",
        "Snippets imported: {}. Skipped existing: {}.",
    ),
    (
        "Importazione non riuscita. Gli snippet esistenti non sono stati modificati.",
        "Import failed. Existing snippets were not modified.",
    ),
    (
        "Il backup supera il limite di 256 MiB.",
        "The backup exceeds the 256 MiB limit.",
    ),
    (
        "Il backup contiene troppi snippet.",
        "The backup contains too many snippets.",
    ),
    (
        "Il file selezionato non è un backup di snippet valido.",
        "The selected file is not a valid snippet backup.",
    ),
    (
        "La versione del backup non è supportata.",
        "The backup version is not supported.",
    ),
    (
        "Il backup contiene uno snippet non valido.",
        "The backup contains an invalid snippet.",
    ),
    (
        "Impossibile leggere il file di backup.",
        "Could not read the backup file.",
    ),
    (
        "Impossibile scrivere il file nella posizione scelta.",
        "Could not write the file to the chosen location.",
    ),
    (
        "Impossibile creare l’archivio ZIP.",
        "Could not create the ZIP archive.",
    ),
    (
        "Impossibile estrarre un'icona dall'eseguibile selezionato.",
        "Could not extract an icon from the selected executable.",
    ),
    // Editors
    (
        "Salva le modifiche o chiudi l'editor per scartarle",
        "Save the changes or close the editor to discard them",
    ),
    (
        "Salva la scorciatoia o chiudi l'editor per scartare le modifiche",
        "Save the shortcut or close the editor to discard the changes",
    ),
    ("Inserisci un nome visualizzato.", "Enter a display name."),
    (
        "Il nome contiene caratteri non validi.",
        "The name contains invalid characters.",
    ),
    (
        "Inserisci il nome del file eseguibile.",
        "Enter the executable file name.",
    ),
    (
        "Usa solo il nome del file, senza cartelle.",
        "Use only the file name, without folders.",
    ),
    (
        "Esiste già un profilo con questo eseguibile.",
        "A profile with this executable already exists.",
    ),
    (
        "Impossibile salvare l'icona del profilo.",
        "Could not save the profile icon.",
    ),
    (
        "Profilo salvato · aggiungi la prima scorciatoia",
        "Profile saved · add the first shortcut",
    ),
    (
        "Impossibile salvare il profilo; l'eseguibile potrebbe esistere già.",
        "Could not save the profile; the executable may already exist.",
    ),
    ("Profilo salvato", "Profile saved"),
    ("Il profilo non esiste più", "The profile no longer exists"),
    (
        "Seleziona un profilo personale da eliminare",
        "Select a personal profile to delete",
    ),
    ("Profilo eliminato", "Profile deleted"),
    (
        "Impossibile eliminare il profilo",
        "Could not delete the profile",
    ),
    (
        "Crea un profilo prima di aggiungere scorciatoie",
        "Create a profile before adding shortcuts",
    ),
    (
        "Nuova scorciatoia · compila la descrizione e registra i tasti",
        "New shortcut · fill the description and record the keys",
    ),
    ("Inserisci una descrizione.", "Enter a description."),
    (
        "La descrizione non può contenere caratteri di controllo.",
        "The description cannot contain control characters.",
    ),
    (
        "Registra una combinazione di tasti.",
        "Record a key combination.",
    ),
    ("Correggi i campi evidenziati", "Fix the highlighted fields"),
    ("Scorciatoia salvata", "Shortcut saved"),
    (
        "Impossibile salvare la scorciatoia.",
        "Could not save the shortcut.",
    ),
    (
        "Impossibile salvare la scorciatoia",
        "Could not save the shortcut",
    ),
    (
        "La scorciatoia non esiste più",
        "The shortcut no longer exists",
    ),
    (
        "Seleziona una scorciatoia personale da eliminare",
        "Select a personal shortcut to delete",
    ),
    (
        "Le scorciatoie predefinite non possono essere eliminate",
        "Default shortcuts cannot be deleted",
    ),
    ("Scorciatoia eliminata", "Shortcut deleted"),
    (
        "Impossibile eliminare la scorciatoia",
        "Could not delete the shortcut",
    ),
    ("Seleziona prima una scorciatoia", "Select a shortcut first"),
    (
        "Nessun tasto predefinito disponibile",
        "No default keys available",
    ),
    (
        "Tasti predefiniti caricati nella bozza · salva per applicare",
        "Default keys loaded into the draft · save to apply",
    ),
    (
        "Impossibile aggiornare i preferiti",
        "Could not update favorites",
    ),
    ("Registrazione annullata", "Recording cancelled"),
    (
        "Premi la combinazione di tasti; Esc annulla",
        "Press the key combination; Esc cancels",
    ),
    (
        "In ascolto… premi la combinazione; Esc annulla",
        "Listening… press the combination; Esc cancels",
    ),
    ("Combinazione registrata", "Combination recorded"),
    ("Elenco attivo: profili", "Active list: profiles"),
    ("Elenco attivo: scorciatoie", "Active list: shortcuts"),
    ("Nessuna scorciatoia trovata", "No shortcuts found"),
    ("Prova con un'altra ricerca.", "Try another search."),
    ("Nessuna scorciatoia", "No shortcuts"),
    (
        "Aggiungine una con + Nuova scorciatoia.",
        "Add one with + New shortcut.",
    ),
    (
        "Le scorciatoie predefinite non possono essere eliminate; puoi modificarle o ripristinarne i tasti.",
        "Default shortcuts cannot be deleted; you can edit them or restore their keys.",
    ),
    (
        "Il profilo non contiene scorciatoie.",
        "The profile contains no shortcuts.",
    ),
    (
        "Verrà rimossa anche la sua scorciatoia.",
        "Its shortcut will also be removed.",
    ),
    (
        "Verranno rimosse anche le sue {} scorciatoie.",
        "Its {} shortcuts will also be removed.",
    ),
    ("Nessun profilo selezionato", "No profile selected"),
    ("Nuova scorciatoia", "New shortcut"),
    ("Dettagli scorciatoia", "Shortcut details"),
    ("Aggiungi (Ctrl+S)", "Add (Ctrl+S)"),
    ("Salva (Ctrl+S)", "Save (Ctrl+S)"),
    (
        "Stai usando i tasti predefiniti.",
        "You are using the default keys.",
    ),
    ("Nuovo profilo", "New profile"),
    ("Modifica profilo", "Edit profile"),
    (
        "Nessuna icona · verrà mostrato il fallback",
        "No icon · the fallback will be shown",
    ),
    ("Icona caricata (PNG/ICO)", "Icon loaded (PNG/ICO)"),
    (
        "Icona estratta dall'eseguibile",
        "Icon extracted from the executable",
    ),
    // Overlay status lines
    (
        "Ripristinare i tasti predefiniti? Invio conferma · Esc annulla",
        "Restore default keys? Enter confirms · Esc cancels",
    ),
    (
        "Preferita aggiunta · F2 alterna · F3 ripristina i predefiniti",
        "Favorite added · F2 toggles · F3 restores defaults",
    ),
    (
        "Preferita rimossa · F2 alterna · F3 ripristina i predefiniti",
        "Favorite removed · F2 toggles · F3 restores defaults",
    ),
    (
        "Impossibile aggiornare il preferito",
        "Could not update the favorite",
    ),
    (
        "Tasti predefiniti ripristinati · F2 preferita · F3 ripristina",
        "Default keys restored · F2 favorite · F3 restore",
    ),
    (
        "La scorciatoia usa già i tasti predefiniti · F2 preferita · F3 ripristina",
        "Shortcut already uses default keys · F2 favorite · F3 restore",
    ),
    (
        "Impossibile ripristinare i tasti predefiniti",
        "Could not restore default keys",
    ),
    (
        "{} · ricerca · Invio seleziona · Esc pulisce/annulla",
        "{} · search · Enter selects · Esc clears/cancels",
    ),
    (
        "{} · Spazio per cercare · rilascia Ctrl per annullare",
        "{} · Space to search · release Ctrl to cancel",
    ),
    (
        "{} · F2 preferita · F3 ripristina i predefiniti",
        "{} · F2 favorite · F3 restore defaults",
    ),
    (
        "{} · copiato negli appunti · Invio incolla",
        "{} · copied to the clipboard · Enter pastes",
    ),
    // Quick actions and entry editor
    ("Apri nel browser", "Open in the browser"),
    ("Scrivi email", "Write email"),
    ("Formatta JSON", "Format JSON"),
    ("Formatta XML/HTML", "Format XML/HTML"),
    ("Pulisci codice", "Tidy code"),
    (
        "Nessuna azione rapida disponibile per questo snippet.",
        "No quick action is available for this snippet.",
    ),
    (
        "Nessuna azione rapida disponibile per questo testo.",
        "No quick action is available for this text.",
    ),
    (
        "Impossibile scrivere negli appunti.",
        "Could not write to the clipboard.",
    ),
    (
        "Contenuto non valido per questa azione.",
        "Invalid content for this action.",
    ),
    (
        "Risultato troppo grande per gli appunti.",
        "Result is too large for the clipboard.",
    ),
    (
        "Il testo non può essere vuoto.",
        "The text cannot be empty.",
    ),
    (
        "Testo troppo grande: massimo 1 MiB.",
        "Text too large: maximum 1 MiB.",
    ),
    (
        "Impossibile salvare l'elemento.",
        "Could not save the entry.",
    ),
    ("Elemento non trovato.", "Entry not found."),
    (
        "Esiste già un elemento con questo testo.",
        "An entry with this text already exists.",
    ),
    (
        "La cronologia supererebbe il limite di {} MiB.",
        "The history would exceed the {} MiB limit.",
    ),
    (
        "Nome e testo sono obbligatori; testo max 1 MiB, max 32 tag da 64 byte.",
        "Name and text are required; text max 1 MiB, max 32 tags of 64 bytes.",
    ),
    (
        "Impossibile salvare lo snippet.",
        "Could not save the snippet.",
    ),
    ("Snippet non trovato.", "Snippet not found."),
    (
        "Impossibile eliminare lo snippet.",
        "Could not delete the snippet.",
    ),
    (
        "Impossibile aggiornare il fissaggio.",
        "Could not update the pin.",
    ),
    (
        "Impossibile rimuovere l'elemento.",
        "Could not remove the entry.",
    ),
    // Clipboard entry rows and kinds
    ("Immagine {}×{}", "Image {}×{}"),
    ("Codice", "Code"),
    ("Testo", "Text"),
    ("Personale", "Personal"),
    ("Predefinito", "Default"),
    ("Predefinita", "Default"),
    // Built-in shortcut catalog (the seeded Java catalog stays original data)
    ("Scorciatoie comuni", "Common shortcuts"),
    ("Ctrl+C — Copia", "Ctrl+C — Copy"),
    ("Ctrl+X — Taglia", "Ctrl+X — Cut"),
    ("Ctrl+V — Incolla", "Ctrl+V — Paste"),
    ("Ctrl+Z — Annulla", "Ctrl+Z — Undo"),
    ("Ctrl+A — Seleziona tutto", "Ctrl+A — Select all"),
    ("Ctrl+T — Nuova scheda", "Ctrl+T — New tab"),
    (
        "Ctrl+Shift+T — Riapri scheda chiusa",
        "Ctrl+Shift+T — Reopen closed tab",
    ),
    (
        "Ctrl+L — Focus barra indirizzi",
        "Ctrl+L — Focus address bar",
    ),
    ("Ctrl+F — Trova nella pagina", "Ctrl+F — Find on page"),
    ("F11 — Schermo intero", "F11 — Toggle full screen"),
    ("Ctrl+N — Nuova finestra", "Ctrl+N — New window"),
    ("Ctrl+O — Apri file", "Ctrl+O — Open file"),
    ("Ctrl+S — Salva", "Ctrl+S — Save"),
    ("Ctrl+F — Trova", "Ctrl+F — Find"),
    ("F5 — Inserisci data e ora", "F5 — Insert date and time"),
    ("Link", "Link"),
    ("Email", "Email"),
    ("JSON", "JSON"),
    ("XML/HTML", "XML/HTML"),
    // Icon dialog errors
    ("Scegli un file PNG o ICO.", "Choose a PNG or ICO file."),
    (
        "Impossibile leggere l'icona selezionata.",
        "Could not read the selected icon.",
    ),
    (
        "Icona troppo grande: massimo 1024×1024.",
        "Icon too large: maximum 1024×1024.",
    ),
    // Buddybar
    ("Azioni disponibili", "Available actions"),
    ("Apri Clipboard", "Open Clipboard"),
    ("Cerca snippet", "Search snippets"),
    (
        "Testi salvati e pronti da incollare",
        "Saved text ready to paste",
    ),
    ("Profili e combinazioni", "Profiles and shortcuts"),
    ("↑ ↓ seleziona", "↑ ↓ select"),
    ("Invio apri", "Enter open"),
    ("Esc chiudi", "Esc close"),
    (
        "Vai alla cronologia degli appunti",
        "Open clipboard history",
    ),
    ("Apri impostazioni", "Open settings"),
    ("Preferenze di ShortcutBuddy", "ShortcutBuddy preferences"),
    ("Appunti", "Clipboard"),
    ("Snippet", "Snippet"),
    ("Immagine", "Image"),
    ("Apri Buddybar", "Open Buddybar"),
    ("Apri catalogo scorciatoie", "Open shortcut catalog"),
    (
        "ShortcutBuddy controlla i conflitti tra le proprie combinazioni. Non può sapere se un altro programma usa la stessa combinazione.",
        "ShortcutBuddy checks for conflicts among its own shortcuts. It cannot know if another program uses the same shortcut.",
    ),
    ("Menu Start", "Start menu"),
    ("Microsoft Store", "Microsoft Store"),
    ("App di test", "Test app"),
    ("MODULO SHELL", "SHELL MODULE"),
    ("AZIONI", "ACTIONS"),
    ("Esegui uno script", "Run a script"),
    ("Chiedi all'AI", "Ask AI"),
    ("Cerca sul web", "Search the web"),
    ("Cerca file e cartelle", "Search files and folders"),
    ("Termina un processo", "Terminate a process"),
    ("Controlla Home Assistant", "Control Home Assistant"),
    ("Shell nella Buddybar", "Shell in Buddybar"),
    ("Shell nel terminale", "Shell in terminal"),
    (
        "WSL · distribuzione predefinita",
        "WSL · default distribution",
    ),
    (
        "Impossibile avviare WSL. Verifica che WSL sia installato.",
        "Could not start WSL. Check that WSL is installed.",
    ),
    ("Esegui nella Buddybar · {}", "Run in Buddybar · {}"),
    ("Esegui nel terminale · {}", "Run in terminal · {}"),
    ("Apri {}", "Open {}"),
    (
        "Apri il terminale senza eseguire un comando.",
        "Open the terminal without running a command.",
    ),
    (
        "Attiva Shell in Impostazioni → Buddybar → Azioni disponibili.",
        "Enable Shell in Settings → Buddybar → Available actions.",
    ),
    (
        "Attiva Script in Impostazioni → Buddybar → Azioni disponibili.",
        "Enable Script in Settings → Buddybar → Available actions.",
    ),
    ("SCRIPT", "SCRIPTS"),
    ("Script JavaScript", "JavaScript script"),
    ("Notifica script", "Script notification"),
    ("Notifica", "Notification"),
    ("Clic per aprire", "Click to open"),
    ("Esecuzione annullata.", "Execution cancelled."),
    ("Script PowerShell 7", "PowerShell 7 script"),
    (
        "PowerShell 7 non disponibile. Installa pwsh per eseguire questo script.",
        "PowerShell 7 is not available. Install pwsh to run this script.",
    ),
    (
        "Impossibile aprire sample-script.md.",
        "Could not open sample-script.md.",
    ),
    (
        "Scegli una cartella esistente.",
        "Choose an existing folder.",
    ),
    ("Nessuno script salvato.", "No saved scripts."),
    ("Nessuno script corrispondente.", "No matching script."),
    (
        "Virgolette o escape non completati.",
        "Unclosed quote or escape sequence.",
    ),
    (
        "Inserisci un alias senza spazi.",
        "Enter an alias without spaces.",
    ),
    (
        "Questo alias è già in uso.",
        "This alias is already in use.",
    ),
    (
        "Impossibile avviare lo script.",
        "Could not start the script.",
    ),
    ("Guida agli script", "Script guide"),
    (
        "Nella Buddybar digita il prefisso, uno spazio e il nome. Continua a scrivere per filtrare gli script.",
        "In Buddybar, type the prefix, a space, and the name. Keep typing to filter scripts.",
    ),
    (
        "Ogni argomento separato da spazi è una voce di args. Usa virgolette singole o doppie per includere spazi; il backslash può fare escape di spazi, virgolette e backslash.",
        "Each space-separated argument becomes one item in args. Use single or double quotes to include spaces; backslash can escape spaces, quotes, and backslashes.",
    ),
    ("Esempio sincrono", "Synchronous example"),
    ("Esempio asincrono", "Asynchronous example"),
    (
        "Usa console.log() o console.error() per l’output. Restituisci un codice da 0 a 255; 0 indica successo. Lo script ha un limite di 15 secondi.",
        "Use console.log() or console.error() for output. Return a code from 0 to 255; 0 means success. Scripts have a fifteen-second limit.",
    ),
    ("Chiudi", "Close"),
    (
        "Scrivi un comando dopo {} e lo spazio.",
        "Type a command after {} and a space.",
    ),
    (
        "Inserisci un prefisso senza spazi.",
        "Enter a prefix without spaces.",
    ),
    (
        "Usa un prefisso diverso dall’altro.",
        "Use a different prefix.",
    ),
    (
        "Impossibile aprire il terminale.",
        "Could not open the terminal.",
    ),
    ("Codice di uscita: {}", "Exit code: {}"),
    ("In esecuzione…", "Running…"),
    ("Tempo limite raggiunto", "Time limit reached"),
    ("Nessun output.", "No output."),
    ("Output troncato.", "Output truncated."),
    (
        "Impossibile eseguire il comando.",
        "Could not run the command.",
    ),
    ("ESPANSIONE TESTO", "TEXT EXPANSION"),
    (
        "Impossibile leggere le espansioni salvate.",
        "Could not read saved expansions.",
    ),
    (
        "Nessuna espansione corrispondente.",
        "No matching expansion.",
    ),
    (
        "Il prefisso : è riservato alle espansioni di testo.",
        "The : prefix is reserved for text expansions.",
    ),
    (
        "Usa un nome diverso dai comandi predefiniti: lettere, numeri, trattino o underscore.",
        "Choose a name other than a built-in command: letters, numbers, hyphens or underscores.",
    ),
    (
        "Inserisci un testo non vuoto di massimo 1 MiB.",
        "Enter nonempty text of at most 1 MiB.",
    ),
    (
        "Questo comando è già in uso.",
        "This command is already in use.",
    ),
    (
        "Attiva Espansione testo in Impostazioni → Buddybar → Azioni disponibili.",
        "Enable Text expansion in Settings → Buddybar → Available actions.",
    ),
    (
        "Questo prefisso è già in uso.",
        "This prefix is already in use.",
    ),
    (
        "Inserisci un modello valido senza spazi.",
        "Enter a valid model without spaces.",
    ),
    ("Inserisci una chiave API valida.", "Enter a valid API key."),
    (
        "Chiave API non valida o non autorizzata.",
        "Invalid or unauthorized API key.",
    ),
    ("Modello non disponibile.", "Model unavailable."),
    (
        "Limite di richieste raggiunto. Riprova tra poco.",
        "Rate limit reached. Try again shortly.",
    ),
    (
        "Richiesta rifiutata dal servizio AI.",
        "The AI service rejected the request.",
    ),
    (
        "Il servizio AI non è disponibile.",
        "The AI service is unavailable.",
    ),
    (
        "Impossibile contattare il servizio AI. Controlla la connessione.",
        "Could not reach the AI service. Check your connection.",
    ),
    ("Risposta AI non valida.", "Invalid AI response."),
    ("Sto interrogando il modello…", "Asking the model…"),
    ("Risposta AI", "AI answer"),
    ("Errore AI", "AI error"),
    (
        "Impossibile avviare la richiesta AI.",
        "Could not start the AI request.",
    ),
    (
        "Attiva AI in Impostazioni → Buddybar → Azioni disponibili.",
        "Enable AI in Settings → Buddybar → Available actions.",
    ),
    (
        "Scrivi una domanda dopo {} e lo spazio.",
        "Write a question after {} and a space.",
    ),
    (
        "La domanda è troppo lunga (massimo {} caratteri).",
        "The question is too long (maximum {} characters).",
    ),
    (
        "Configura il modello AI in Impostazioni → Buddybar → Azioni disponibili.",
        "Configure the AI model in Settings → Buddybar → Available actions.",
    ),
    ("Chiedi a {} con il modello {}", "Ask {} with model {}"),
    ("Chiave API {}", "{} API key"),
    (
        "Inserisci la chiave API {} in Impostazioni → Buddybar → Azioni disponibili.",
        "Enter the {} API key in Settings → Buddybar → Available actions.",
    ),
    (
        "Impossibile leggere la chiave API.",
        "Could not read the API key.",
    ),
    (
        "Impossibile preparare la sessione OpenCode Go.",
        "Could not prepare the OpenCode Go session.",
    ),
    (
        "Attiva Ricerca web in Impostazioni → Buddybar → Azioni disponibili.",
        "Enable Web search in Settings → Buddybar → Available actions.",
    ),
    (
        "Scrivi il testo da cercare dopo {} e lo spazio.",
        "Write the search text after {} and a space.",
    ),
    (
        "Il testo da cercare è troppo lungo (massimo {} caratteri).",
        "The search text is too long (maximum {} characters).",
    ),
    (
        "Impossibile aprire il browser predefinito.",
        "Could not open the default browser.",
    ),
    ("Cerca \"{}\" con {}", "Search \"{}\" with {}"),
    (
        "Apre il risultato nel browser predefinito.",
        "Opens the result in the default browser.",
    ),
    ("RICERCA WEB", "WEB SEARCH"),
    (
        "Nessun motore di ricerca corrispondente a @{}.",
        "No search engine matches @{}.",
    ),
    (
        "Motore di ricerca sconosciuto: @{}.",
        "Unknown search engine: @{}.",
    ),
    (
        "Scrivi il testo da cercare dopo @{}.",
        "Write the search text after @{}.",
    ),
    (
        "Scrivi la domanda dopo @{}.",
        "Write the question after @{}.",
    ),
    (
        "Nessun provider AI configurato. Aggiungi una chiave API in Impostazioni → Buddybar → Azioni disponibili.",
        "No AI provider is configured. Add an API key in Settings → Buddybar → Available actions.",
    ),
    (
        "Nessun provider AI corrispondente a @{}.",
        "No AI provider matches @{}.",
    ),
    ("Provider AI sconosciuto: @{}.", "Unknown AI provider: @{}."),
    // File search
    ("Interno", "Internal"),
    ("Scegli cartella da cercare", "Choose a folder to search"),
    (
        "La cartella selezionata non esiste più.",
        "The selected folder no longer exists.",
    ),
    (
        "Questa cartella è già nell’elenco o è contenuta in un’altra.",
        "This folder is already in the list or is inside another one.",
    ),
    ("Cartella non valida.", "Invalid folder."),
    (
        "Attiva Ricerca file in Impostazioni → Buddybar → Azioni disponibili.",
        "Enable File search in Settings → Buddybar → Available actions.",
    ),
    (
        "Scrivi il nome di un file o di una cartella dopo il prefisso e uno spazio.",
        "Write a file or folder name after the prefix and a space.",
    ),
    (
        "Il testo da cercare è troppo lungo (massimo 200 caratteri).",
        "The search text is too long (maximum 200 characters).",
    ),
    (
        "Impossibile aprire l’elemento selezionato.",
        "Could not open the selected item.",
    ),
    ("FILE E CARTELLE", "FILES AND FOLDERS"),
    (
        "Nessun file o cartella corrispondente.",
        "No matching file or folder.",
    ),
    ("Ricerca in corso…", "Searching…"),
    (
        "Ricerca file non disponibile.",
        "File search is unavailable.",
    ),
    (
        "Everything non è installato o non è in esecuzione.",
        "Everything is not installed or not running.",
    ),
    (
        "Everything non è pronto. Riprova tra poco.",
        "Everything is not ready yet. Try again shortly.",
    ),
    ("Everything non risponde.", "Everything is not responding."),
    ("PROCESSI", "PROCESSES"),
    (
        "Attiva Kill processi in Impostazioni → Buddybar → Azioni disponibili.",
        "Enable Kill processes in Settings → Buddybar → Available actions.",
    ),
    ("Nessun processo corrispondente.", "No matching process."),
    ("Caricamento processi.", "Loading processes."),
    (
        "Impossibile leggere i processi attivi.",
        "Could not read running processes.",
    ),
    (
        "Processo terminato: {} (PID {}).",
        "Process terminated: {} (PID {}).",
    ),
    (
        "Non puoi terminare ShortcutBuddy da qui.",
        "You cannot terminate ShortcutBuddy from here.",
    ),
    (
        "Processo di sistema protetto: non può essere terminato.",
        "Protected system process: it cannot be terminated.",
    ),
    (
        "Il processo non è più in esecuzione.",
        "The process is no longer running.",
    ),
    (
        "Permesso negato: il processo richiede privilegi superiori.",
        "Permission denied: the process requires higher privileges.",
    ),
    (
        "Impossibile terminare il processo.",
        "Could not terminate the process.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_maps_known_keys_and_falls_back_to_italian() {
        assert_eq!(translate("Esci\0", false), "Esci\0");
        assert_eq!(translate("Esci\0", true), "Exit\0");
        assert_eq!(translate("Testo inesistente", true), "Testo inesistente");
    }

    #[test]
    fn english_pairs_have_unique_keys_and_positional_placeholder_consistency() {
        let mut seen = std::collections::HashSet::new();
        for (it, en) in EN_PAIRS {
            assert!(seen.insert(it), "duplicate key: {it}");
            assert_eq!(
                it.matches("{}").count(),
                en.matches("{}").count(),
                "placeholder mismatch: {it}"
            );
        }
    }

    #[test]
    fn tf_substitutes_arguments_in_order() {
        let out = tf("Immagine {}×{}", &["800".to_owned(), "600".to_owned()]);
        assert_eq!(out, "Immagine 800×600");
        let out = tf("Immagine {}×{}", &["800".to_owned()]);
        assert_eq!(out, "Immagine 800×");
    }
}
