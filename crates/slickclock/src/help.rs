//! What the Help page says.

pub struct Topic {
    pub title: &'static str,
    /// Names and what they are. One without a name is a paragraph.
    pub facts: &'static [(&'static str, &'static str)],
}

const fn topic(title: &'static str, facts: &'static [(&'static str, &'static str)]) -> Topic {
    Topic { title, facts }
}

pub const TOPICS: [Topic; 18] = [
    topic(
        "Start here",
        &[
            (
                "",
                "SlickClock puts your own clock on the taskbar, and has a command bar and notes. Each can be turned off on its page.",
            ),
            (
                "Tray icon",
                "Click it for the command bar. Right-click it for everything else.",
            ),
            (
                "Win+Q",
                "Brings up the command bar, unless you chose another hotkey on its page. Open at the pointer brings it to the mouse, and it goes back when you leave it.",
            ),
            (
                "Win+J",
                "Opens your notes, unless you chose another hotkey on the Notes page.",
            ),
            (
                "Settings",
                "The clock's pages change when you choose Apply or OK. The others save as you go.",
            ),
        ],
    ),
    topic(
        "The clock",
        &[
            (
                "",
                "Your clock lies on top of the Windows clock, which is not changed. Turn yours off, and the Windows clock is back.",
            ),
            (
                "Point at it",
                "Shows the full date. Change that under Tooltip format on the Clock page.",
            ),
            (
                "Click it",
                "Opens the Windows calendar and notifications, unless you chose something else on the Calendar page.",
            ),
            (
                "Open the command bar when I click the clock",
                "Turn this on near the bottom of the Clock page. When the bar is off, the clock uses your usual click action.",
            ),
            (
                "clocksettings",
                "Type this in the command bar to open the Clock page, even with the clock off. A word with this name takes precedence.",
            ),
            (
                "Right-click it",
                "Opens a menu with Settings and Check taskbars again.",
            ),
            (
                "Look",
                "Font, size and alignment are on the Clock page. The colors follow the taskbar, unless you choose your own.",
            ),
            (
                "Hourly chime",
                "Below the clock's settings. A short sound every hour, or some minutes before it. It works with the clock off too. Windows Sound settings can give it another sound; until then it is the usual beep.",
            ),
            (
                "Save this clock as",
                "Keeps the format and size, to pick later under Start from a preset.",
            ),
            (
                "Position page",
                "All displays or one, the left side, a second clock, and moving it a little.",
            ),
        ],
    ),
    topic(
        "Clock format",
        &[
            (
                "",
                "The format on the Clock page says what your clock shows. A code starts with %, and other text shows as you type it. Press Enter for a second line.",
            ),
            ("%H:%M", "Hour and minute, as in 09:05. %S is the second."),
            ("%I:%M %p", "The 12-hour clock, as in 09:05 AM."),
            ("%a, %A", "The day, short or in full: Tue, Tuesday."),
            (
                "%d/%m/%Y",
                "Day, month and year, as in 13/10/2026. %y is the year in two digits.",
            ),
            ("%b, %B", "The month, short or in full: Oct, October."),
            ("%V", "The ISO week number."),
            (
                "%g%V.%u",
                "The ISO week date, as in 2642.2. %u is the day of the week, from Monday as 1. %G is the year of the week in full.",
            ),
            ("%j", "The day of the year."),
            (
                "%-d, %-H",
                "A - leaves out the zero in front. This also works with m, j, I, M, S and V.",
            ),
            (
                "%{%H:%M%}",
                "The time in the second time zone, which you choose below the format.",
            ),
            ("%%", "A percent sign."),
            (
                "",
                "Day and month names are English. Use day and month names from Windows gives those of your own language.",
            ),
        ],
    ),
    topic(
        "Calendar",
        &[
            (
                "",
                "The clock has a calendar with ISO week numbers. To open it with a click, choose it under When you click the clock on the Calendar page.",
            ),
            (
                "cal",
                "This word in the command bar opens it too, also when the clock is off.",
            ),
            (
                "Win+N",
                "Opens your notifications, when a click on the clock no longer does.",
            ),
            (
                "Arrow keys",
                "Go to another day. Page Up and Page Down go to another month.",
            ),
            ("T", "Goes back to today."),
            ("Ctrl+C", "Copies the selected day in your own format."),
            ("Esc", "Closes the calendar."),
        ],
    ),
    topic(
        "The command bar",
        &[
            (
                "",
                "Type a word in the command bar and press Enter. A word can open a program, a folder, a file or a web page.",
            ),
            (
                "",
                "Anything that is not one of your words is tried as a web address or a program.",
            ),
            (
                "",
                "Some words need input, such as what to search for. Type it after the word, or press Enter and the bar asks for it.",
            ),
            (
                "",
                "If a word is one punctuation mark, such as ?, you can type the input straight after it: ?cats.",
            ),
            (
                "Include in Alt-Tab",
                "On the Command bar page. Off by default, so Alt-Tab skips the bar.",
            ),
        ],
    ),
    topic(
        "Between commands",
        &[
            (
                "",
                "The bar can show these while you are not using it. Put them in What it shows, with any text around them.",
            ),
            (
                "{time} {time12}",
                "The time, as 15:04 or 3:04 pm. {seconds} is separate.",
            ),
            (
                "{time:+5:30}",
                "The time somewhere else, by how far it is ahead of UTC (+) or behind it (-). Also for {time12}, {date} and {isodate}.",
            ),
            (
                "",
                "Such a time does not follow summer time. Change the number when the clocks change there.",
            ),
            ("{date} {isodate}", "The date, as Tue 29 Dec or 2026-12-29."),
            (
                "{week} {dayofyear}",
                "The number of the week and of the day in the year.",
            ),
            (
                "{days:12/25}",
                "Days until that date, month first. With a year, such as {days:2026/12/25}, it can also be in the past.",
            ),
            (
                "{cpu} {mem} {battery}",
                "How busy the processor is, how full the memory is, and the battery.",
            ),
            (
                "{ip}",
                "The IPv4 address of this computer on the local network, or - without a network.",
            ),
            (
                "{disk} {disk:D}",
                "Free space on the system drive, or on the drive named by the letter.",
            ),
            (
                "{host} {user}",
                "The name of this computer and of your account.",
            ),
            (
                "Only the text",
                "Leaves out the background and the stripe. To move the bar, press its hotkey first.",
            ),
            (
                "Ghost mode",
                "While the bar is idle, clicks pass through it to what is behind. Press its hotkey to use it.",
            ),
        ],
    ),
    topic(
        "Commands",
        &[
            ("add", "Make a word. add np starts one named np."),
            ("setup", "Open the settings."),
            ("jot", "Open your notes."),
            ("help", "Open this page."),
            ("import", "Bring in a word pack."),
            ("export", "Save your words to a word pack."),
            ("corner", "Move the bar to the nearest corner."),
            (
                "savepos",
                "Make a word that moves the bar to where it is now.",
            ),
            (
                "hide",
                "Hide the bar until you press its hotkey. hide auto keeps it hidden between commands, hide off shows the time and CPU again.",
            ),
            ("quit", "Close SlickClock."),
        ],
    ),
    topic(
        "Keys",
        &[
            ("Enter", "Run what you typed."),
            ("Shift+Enter", "Run it without remembering it."),
            ("Ctrl+Enter", "Open www.(text).com."),
            ("Ctrl+Shift+Enter", "Run it as administrator."),
            ("Ctrl+Alt+Shift+Enter", "Run it as another user."),
            ("Alt+Enter", "Give the text to your word _a."),
            ("Esc", "Clear the bar, and the second time leave it."),
            (
                "Up, Down",
                "Earlier and later commands that start with your text. Red ones failed.",
            ),
            (
                "Tab, Shift+Tab",
                "Go to the next or previous slash or space.",
            ),
            (
                "Ctrl+Backspace",
                "Delete back to the previous slash or space.",
            ),
            (
                "Alt+F",
                "List what starts with your text. With Shift, what has it anywhere.",
            ),
            ("Alt+M", "List your words."),
            ("Alt+S", "Search the Start menu."),
            ("Ctrl+F, Ctrl+I", "Pick a file and insert its name."),
            ("Ctrl+K", "Fill in %NAME%, an environment variable."),
            ("Ctrl+T", "Swap the last two terms."),
            ("Ctrl+/, Ctrl+\\", "Turn all slashes that way."),
            (
                "Ctrl+Delete",
                "Forget this command. With Shift, forget all of them. Clear on the Command bar page does the same.",
            ),
        ],
    ),
    topic(
        "Sums",
        &[
            (
                "",
                "Start with = to calculate. Ctrl+C then copies the answer.",
            ),
            (
                "=12*34",
                "Also + - / % for the remainder, ^ for powers, and ( ).",
            ),
            ("=sqrt(2)^2", "Also abs, round, floor, ceil and int."),
            (
                "=sin(pi/2)",
                "Also cos, tan, asin, acos and atan. Angles are in radians.",
            ),
            (
                "=log(1000)",
                "Base 10. Also ln, log2 and exp, and the number e.",
            ),
            (
                "=hex(255)",
                "Also bin and dec. 0xFF is a hexadecimal number.",
            ),
        ],
    ),
    topic(
        "Input in a word",
        &[
            ("", "Put these in Opens or Parameters of a word."),
            ("$W$", "Your input, made suitable for a web address."),
            ("$I$", "Your input exactly as typed."),
            (
                "$C$",
                "The text on the clipboard, or the files copied there.",
            ),
            ("%NAME%", "An environment variable."),
            ("$D$", "The drive that SlickClock is on."),
            ("$SRPATH$", "The folder that SlickClock is in."),
            (
                "",
                "A word asks for input if it has $W$ or $I$. Two words with the same name both run.",
            ),
            (
                "",
                "The list on the Words page says which words share a name. Type same name in Find a word to see only those.",
            ),
            (
                "Clone word",
                "On the Words page, makes a copy of the word without its name. Give the copy a name to save it.",
            ),
            (
                "Copy as text",
                "On the Words page, copies the selected word as a .qrs block that you can paste into a file or share.",
            ),
            (
                "Run as",
                "Current user, Administrator, or Another user. Another user asks Windows for the account.",
            ),
            (
                "From a running program",
                "On the Words page, puts the path of an open program in Opens.",
            ),
        ],
    ),
    topic(
        "Macros",
        &[
            ("", "Put these in Opens of a word."),
            (
                "@multi@",
                "Run several words. Parameters has them, such as mail@news@@music. Each extra @ waits a second.",
            ),
            (
                "@copy@",
                "Copy Parameters, or the text in a file: file:C:\\path.txt.",
            ),
            ("@setpos@", "Move the bar. Parameters is x,y or x,y,width."),
            ("@calendar@", "Open the calendar."),
            ("@screensave@", "Start the screen saver."),
            ("@standby@", "Let the computer sleep."),
            ("@hibernate@", "Hibernate the computer."),
            ("@shutdown@", "Shut the computer down."),
        ],
    ),
    topic(
        "Special words",
        &[
            (
                "",
                "Make a word with one of these names, and it runs by itself.",
            ),
            ("_startup", "When the command bar starts."),
            ("_displaychange", "When the screen size changes."),
            ("_default", "For any text that nothing else could open."),
            ("_a", "For the text you typed when you press Alt+Enter."),
        ],
    ),
    topic(
        "Import and export",
        &[
            (
                "",
                "The Words page can import SlickRun word packs (.qrs) and libraries (.srl), and export your own words.",
            ),
            (
                "",
                "While something is typed in Find a word, Export writes only the words that are listed. export in the bar still writes every word.",
            ),
            (
                "",
                "A word that SlickRun ran as administrator or as another user keeps that choice.",
            ),
            (
                "",
                "If a pack has names you already use, SlickClock asks once whether to keep yours, use the imported ones, or keep both.",
            ),
            (
                "",
                "words-backup.qrs has your words from before the last import. To get them back, import that file.",
            ),
        ],
    ),
    topic(
        "Mouse",
        &[
            ("Orange stripe", "Drag it to move the bar."),
            (
                "Move",
                "In the bar's menu, then arrow keys. Enter keeps the place, Esc puts it back. Shift+F10 or the menu key opens the menu.",
            ),
            ("Right edge", "Drag it to make the bar wider or narrower."),
            (
                "Right-click",
                "Opens the bar's menu. Shift+F10 and the menu key do the same.",
            ),
            (
                "Words",
                "In the bar's menu, a list of your words. Choose one to run it.",
            ),
            (
                "Lock position",
                "In the bar's menu, keeps the bar where it is, or lets you move and stretch it again.",
            ),
            ("Drop a file or link", "On the bar, to make a word for it."),
            (
                "Drop text",
                "On the bar, to add it to the end of your notes.",
            ),
            ("Drop on the notes", "Adds it where the cursor is."),
            (
                "Sounds",
                "Windows Sound settings has Command success, Command failure, Notes drop and Hourly chime. The first three start silent, so you can pick a sound there.",
            ),
        ],
    ),
    topic(
        "Notes",
        &[
            ("", "Your notes are saved as you type."),
            ("Ctrl+F", "Find. F3 goes to the next one."),
            ("Ctrl+D", "Insert the date and time."),
            (
                "Ctrl+Shift+U",
                "Write the selected text in capitals. Ctrl+U writes it in small letters.",
            ),
            ("Esc", "Close the notes."),
            (
                "Undo changes",
                "Puts the notes back as they were when you opened them, or when they last changed elsewhere.",
            ),
            (
                "On more computers",
                "On the Notes page of Settings, choose the same file in a synced folder, such as OneDrive, on each computer. SlickClock shows changes from the others, and keeps both versions if the same line changed twice.",
            ),
        ],
    ),
    topic(
        "From other programs",
        &[
            (
                "",
                "Start SlickClock with text after its name to run that text in the bar.",
            ),
            (
                "slickclock.exe np",
                "Runs the word np, as if you had typed it.",
            ),
        ],
    ),
    topic(
        "Your files",
        &[
            (
                "",
                "Everything except the clock's own settings is in %APPDATA%\\SlickClock.",
            ),
            (
                "settings.json",
                "The switches, and the options of the bar and notes.",
            ),
            ("words.json", "Your words."),
            (
                "words-backup.qrs",
                "Your words from before the last import, or the first change since SlickClock started.",
            ),
            (
                "notes.txt",
                "Your notes, as plain text, unless you chose another file. notes-backup.txt has notes that made room for yours when you moved back.",
            ),
            ("history.txt", "What you typed in the bar."),
        ],
    ),
    topic(
        "If something is wrong",
        &[
            (
                "Windows clock shows",
                "Read Status on the Support page. It says why, and what to do. Then try Check taskbars again in the clock's menu.",
            ),
            (
                "Text does not fit",
                "Use a shorter format or a smaller size.",
            ),
            (
                "Gone after a restart",
                "Turn on Start with Windows on the General page.",
            ),
            (
                "Not on every screen",
                "Set Displays to All displays on the Position page.",
            ),
            (
                "Hotkey does nothing",
                "Another program may have it. The bar then says which one it uses instead. Choose another on its page. Take this hotkey even if Windows owns it can take Win+R and the like. That uses a keyboard hook, which is off by default, records nothing, and cannot take Win+L.",
            ),
            (
                "Bar does not start",
                "Only one command bar runs at a time. Close standalone Blurt, then turn on the command bar in SlickClock.",
            ),
            (
                "Report a problem",
                "This button on the Support page opens a form. Copy diagnostics gives you the details to paste there.",
            ),
        ],
    ),
];

/// The topics that say something about `find`, and what each has to show for it: all of it if the title matches.
pub fn matching(find: &str) -> Vec<(usize, Vec<(&'static str, &'static str)>)> {
    let find = find.trim().to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&find);
    let facts = |t: &Topic| {
        t.facts
            .iter()
            .filter(|(name, what)| has(t.title) || has(name) || has(what))
            .copied()
            .collect::<Vec<_>>()
    };
    TOPICS
        .iter()
        .map(facts)
        .enumerate()
        .filter(|(_, facts)| !facts.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_explained() {
        let names: Vec<&str> = TOPICS
            .iter()
            .find(|t| t.title == "Commands")
            .unwrap()
            .facts
            .iter()
            .map(|f| f.0)
            .collect();
        for (name, _) in blurt::engine::BUILTINS {
            assert!(names.contains(&name), "{name}");
        }
        assert_eq!(names.len(), blurt::engine::BUILTINS.len());
    }

    #[test]
    fn every_field_of_the_bar_is_explained() {
        let text: String = TOPICS
            .iter()
            .find(|t| t.title == "Between commands")
            .unwrap()
            .facts
            .iter()
            .map(|(name, what)| format!("{name} {what} "))
            .collect();
        for field in [
            "time",
            "time12",
            "seconds",
            "date",
            "isodate",
            "week",
            "dayofyear",
            "days:12/25",
            "cpu",
            "mem",
            "battery",
            "ip",
            "disk",
            "disk:D",
            "host",
            "user",
        ] {
            assert!(text.contains(&format!("{{{field}}}")), "{field}");
        }
    }

    #[test]
    fn every_format_code_is_explained() {
        let text: String = TOPICS
            .iter()
            .find(|t| t.title == "Clock format")
            .unwrap()
            .facts
            .iter()
            .map(|(name, what)| format!("{name} {what} "))
            .collect();
        for (code, _) in clock_windows::settings_model::FORMAT_TOKENS {
            assert!(text.contains(code), "{code}");
        }
    }

    #[test]
    fn searching_finds_names_explanations_and_titles() {
        assert_eq!(matching("").len(), TOPICS.len());
        let found = |find: &str| {
            matching(find)
                .iter()
                .map(|(at, facts)| (TOPICS[*at].title, facts.len()))
                .collect::<Vec<_>>()
        };
        assert_eq!(found(" clipBOARD "), [("Input in a word", 1)]);
        assert_eq!(found("Clone word"), [("Input in a word", 1)]);
        assert_eq!(found("Copy as text"), [("Input in a word", 1)]);
        assert_eq!(found("@multi"), [("Macros", 1)]);
        assert_eq!(found("special words"), [("Special words", 5)]);
        assert_eq!(found("%G"), [("Clock format", 1)]);
        assert!(found("no such thing").is_empty());
    }
}
