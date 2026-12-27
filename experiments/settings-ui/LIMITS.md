# Limits written before measuring

Issue #249 asks that limits be agreed **before** the numbers are collected, so the
result decides. The agent wrote these from the issue's suggestions before measuring.
The maintainer has since replaced the download limit; see below.

**Changed by the maintainer after the first run:** about 10 MB for the portable ZIP with
the new Settings window included, instead of the 0.5.0 installer size. Users may be asked
to install the Windows App Runtime once; it does not count towards that size.

| Limit | Rule |
| --- | --- |
| Usable window | Median repeated start **≤ 1.0 s** from process start to the first painted Date and time page |
| Memory returned | After the Settings **process exits**, no leftover private working set or private commit from that candidate |
| Clock idle use | A separate Settings process must not change the clock's own idle CPU or memory. This experiment does not keep the clock running; a candidate that can only be hosted in the clock process fails this limit unless later measured otherwise |
| First start after reboot | Reported, not a pass/fail. Reboot may be unavailable on this runner |
| Download size | Reported against the 0.5.0 baseline (1.29 MB portable ZIP, 2.79 MB installer). A candidate whose **user-facing download** is larger than the 0.5.0 installer fails unless the extra bytes are only an already-installed OS runtime |
| Idle CPU | Reported over at least one minute. Median **> 1% of the machine** while the page is open and idle fails |
| Calendar | A framework calendar that cannot show ISO week numbers is not sufficient; a custom month grid is required. If that grid cannot be built, the calendar verdict is reject or look again later |
| Time box | If a candidate cannot build the page, that is a result |

Pass/fail uses five release runs on the same machine, median and spread
(min–max). Hardware, Windows build and exact crate versions are recorded with
the table.
