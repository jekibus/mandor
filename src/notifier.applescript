-- Content of ~/.mandor/Mandor.app, a small app Mandor creates for notifications.
-- Mandor leaves a message in ~/.mandor/run/note, then opens this app.
-- No message means the notification was clicked: leave a mark in ~/.mandor/run/clicked so
-- that Mandor opens the right place, then bring its terminal to the front.

on run
	-- An error here must not open a dialog.
	try
		set app_path to POSIX path of (path to me)
		set base_folder to do shell script "dirname " & quoted form of app_path
		set note_file to quoted form of (base_folder & "/run/note")
		set terminal_file to quoted form of (base_folder & "/run/terminal")

		set shown to false
		repeat
			-- The first line is the title, the second is the text.
			set pending to do shell script "cat " & note_file & " 2>/dev/null; rm -f " & note_file
			if pending is "" then exit repeat
			display notification (paragraph 2 of pending) with title (paragraph 1 of pending)
			set shown to true
			-- Give macOS time to show it before this app quits.
			delay 1
		end repeat

		if not shown then
			do shell script "touch " & quoted form of (base_folder & "/run/clicked")
			do shell script "open -b \"$(cat " & terminal_file & ")\""
		end if
	end try
end run
