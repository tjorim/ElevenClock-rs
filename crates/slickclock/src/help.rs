//! What the Help page says about the command bar and notes.

pub struct Topic {
    pub title: &'static str,
    /// Names and what they are. One without a name is a paragraph.
    pub facts: &'static [(&'static str, &'static str)],
}

const fn topic(title: &'static str, facts: &'static [(&'static str, &'static str)]) -> Topic {
    Topic { title, facts }
}

pub const TOPICS: [Topic; 12] = [
    topic(
        "Start here",
        &[
            ("", "Type a word in the command bar and press Enter. A word can open a program, a folder, a file or a web page."),
            ("", "Anything that is not one of your words is tried as a web address or a program."),
            ("", "Some words need input, such as what to search for. Type it after the word, or press Enter and the bar asks for it."),
            ("Win+Q", "Brings up the bar, unless you chose another hotkey on the Command bar page."),
            ("Win+J", "Opens your notes, unless you chose another hotkey on the Notes page."),
        ],
    ),
    topic(
        "Commands",
        &[
            ("add", "Make a word."),
            ("setup", "Open the settings."),
            ("jot", "Open your notes."),
            ("help", "Open this page."),
            ("import", "Bring in a word pack."),
            ("export", "Save your words to a word pack."),
            ("corner", "Move the bar to the nearest corner."),
            ("savepos", "Make a word that moves the bar to where it is now."),
            ("hide", "Hide the bar until you press its hotkey."),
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
            ("Alt+Enter", "Give the text to your word _a."),
            ("Esc", "Clear the bar, and the second time leave it."),
            ("Up, Down", "Earlier and later commands that start with your text."),
            ("Tab, Shift+Tab", "Go to the next or previous slash or space."),
            ("Alt+F", "List what starts with your text. With Shift, what has it anywhere."),
            ("Alt+M", "List your words."),
            ("Alt+S", "Search the Start menu."),
            ("Ctrl+F, Ctrl+I", "Pick a file and insert its name."),
            ("Ctrl+K", "Fill in %NAME%, an environment variable."),
            ("Ctrl+T", "Swap the last two terms."),
            ("Ctrl+/, Ctrl+\\", "Turn all slashes that way."),
            ("Ctrl+Delete", "Forget this command. With Shift, forget all of them."),
        ],
    ),
    topic(
        "Sums",
        &[
            ("", "Start with = to calculate. Ctrl+C then copies the answer."),
            ("=12*34", "Also + - / % for the remainder, ^ for powers, and ( )."),
            ("=sqrt(2)^2", "Also abs, round, floor, ceil and int."),
            ("=sin(pi/2)", "Also cos, tan, asin, acos and atan. Angles are in radians."),
            ("=log(1000)", "Base 10. Also ln, log2 and exp, and the number e."),
            ("=hex(255)", "Also bin and dec. 0xFF is a hexadecimal number."),
        ],
    ),
    topic(
        "Input in a word",
        &[
            ("", "Put these in Opens or Parameters of a word."),
            ("$W$", "Your input, made suitable for a web address."),
            ("$I$", "Your input exactly as typed."),
            ("$C$", "The text on the clipboard."),
            ("%NAME%", "An environment variable."),
            ("$D$", "The drive that SlickClock is on."),
            ("$SRPATH$", "The folder that SlickClock is in."),
            ("", "A word asks for input if it has $W$ or $I$. Two words with the same name both run."),
        ],
    ),
    topic(
        "Macros",
        &[
            ("", "Put these in Opens of a word."),
            ("@multi@", "Run several words. Parameters has them, such as mail@news@@music. Each extra @ waits a second."),
            ("@copy@", "Copy Parameters, or the text in a file: file:C:\\path.txt."),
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
            ("", "Make a word with one of these names, and it runs by itself."),
            ("_startup", "When the command bar starts."),
            ("_displaychange", "When the screen size changes."),
            ("_default", "For any text that nothing else could open."),
            ("_a", "For the text you typed when you press Alt+Enter."),
        ],
    ),
    topic(
        "Import and export",
        &[
            ("", "The Words page can import SlickRun word packs (.qrs) and libraries (.srl), and export your own words."),
            ("", "If a pack has names you already use, SlickClock asks once whether to keep yours, use the imported ones, or keep both."),
            ("", "words-backup.qrs has your words from before the last import. To get them back, import that file."),
        ],
    ),
    topic(
        "Mouse",
        &[
            ("Orange stripe", "Drag it to move the bar."),
            ("Right edge", "Drag it to make the bar wider or narrower."),
            ("Right-click", "Opens the bar's menu."),
            ("Drop a file or link", "On the bar, to make a word for it."),
            ("Drop text", "On the bar, to add it to the end of your notes."),
            ("Drop on the notes", "Adds it where the cursor is."),
        ],
    ),
    topic(
        "Notes",
        &[
            ("", "Your notes are saved as you type."),
            ("Ctrl+F", "Find. F3 goes to the next one."),
            ("Ctrl+D", "Insert the date and time."),
            ("Esc", "Close the notes."),
            ("Undo changes", "Puts the notes back as they were when you opened them."),
        ],
    ),
    topic(
        "From other programs",
        &[
            ("", "Start SlickClock with text after its name to run that text in the bar."),
            ("slickclock.exe np", "Runs the word np, as if you had typed it."),
        ],
    ),
    topic(
        "Your files",
        &[
            ("", "Everything except the clock's own settings is in %APPDATA%\\SlickClock."),
            ("settings.json", "The switches, and the options of the bar and notes."),
            ("words.json", "Your words."),
            ("words-backup.qrs", "Your words from before the last import, or the first change since SlickClock started."),
            ("notes.txt", "Your notes, as plain text."),
            ("history.txt", "What you typed in the bar."),
        ],
    ),
];

/// The topics that say something about `find`, and what each has to show for it: all of it if the title matches.
pub fn matching(find: &str) -> Vec<(usize, Vec<(&'static str, &'static str)>)> {
    let find = find.trim().to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&find);
    let facts = |t: &Topic| t.facts.iter().filter(|(name, what)| has(t.title) || has(name) || has(what)).copied().collect::<Vec<_>>();
    TOPICS.iter().map(facts).enumerate().filter(|(_, facts)| !facts.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_explained() {
        let names: Vec<&str> = TOPICS[1].facts.iter().map(|f| f.0).collect();
        for (name, _) in blurt::engine::BUILTINS {
            assert!(names.contains(&name), "{name}");
        }
        assert_eq!(names.len(), blurt::engine::BUILTINS.len());
    }

    #[test]
    fn searching_finds_names_explanations_and_titles() {
        assert_eq!(matching("").len(), TOPICS.len());
        let found = |find: &str| matching(find).iter().map(|(at, facts)| (TOPICS[*at].title, facts.len())).collect::<Vec<_>>();
        assert_eq!(found(" clipBOARD "), [("Input in a word", 1)]);
        assert_eq!(found("@multi"), [("Macros", 1)]);
        assert_eq!(found("macros"), [("Macros", TOPICS[5].facts.len())]);
        assert!(found("no such thing").is_empty());
    }
}
