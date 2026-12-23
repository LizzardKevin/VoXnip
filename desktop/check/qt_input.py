"""Offline paste fixture for Qt 6 (PySide6) and Qt 5 (PyQt5)."""
import os
import sys
from queue import Empty, Queue
from threading import Thread

if os.environ.get("VOXNIP_QT_VERSION") == "5":
    from PyQt5.QtCore import QEvent, QTimer
    from PyQt5.QtWidgets import QApplication, QTextEdit, QVBoxLayout, QWidget
else:
    from PySide6.QtCore import QEvent, QTimer
    from PySide6.QtWidgets import QApplication, QTextEdit, QVBoxLayout, QWidget


class ChatWindow(QWidget):
    delayed = False

    def event(self, event):
        if event.type() == QEvent.WindowActivate and self.delayed:
            self.delayed = False
            fields["chat"].clearFocus()
            QTimer.singleShot(54, fields["chat"].setFocus)
        return super().event(event)


class Field(QTextEdit):
    def canInsertFromMimeData(self, data):
        return data.hasImage()

    def insertFromMimeData(self, data):
        image = "1:image/png" if data.hasImage() else "0:-"
        if self.key == "draft" and self.toPlainText() != "Saved draft":
            samples.append("unexpected-draft-change")
        samples.append(self.key + ":" + image)


def read_commands():
    for line in sys.stdin:
        commands.put(line.strip())
    commands.put("exit")


def respond():
    try:
        command = commands.get_nowait()
    except Empty:
        return
    if command == "exit":
        app.quit()
    elif command == "delay":
        window.delayed = True
        print("delay", flush=True)
    elif command == "move":
        cursor = fields["draft"].textCursor()
        cursor.setPosition(2)
        fields["draft"].setTextCursor(cursor)
        print("move", flush=True)
    elif command == "read":
        print(",".join(samples) or "none", flush=True)
    else:
        name, _, mode = command.partition(" ")
        if mode != "passive":
            samples.clear()
            window.activateWindow()
        field = fields[name]
        field.setFocus()
        if name == "draft":
            cursor = field.textCursor()
            cursor.setPosition(len(field.toPlainText()))
            field.setTextCursor(cursor)
        if name == "selected":
            field.selectAll()
        print(name, flush=True)


app = QApplication([])
host = "mmui::ChatSingleWindow" if os.environ.get("VOXNIP_SINGLE_CHAT") else "mmui::MainWindow"
window = type(host, (ChatWindow,), {})()
window.setWindowTitle("VoXnip verification · Qt")
layout = QVBoxLayout(window)
fields = {}
for key, kind in (("chat", "ChatInputField"), ("search", "SearchEdit"),
                  ("selected", "ChatInputField"), ("locked", "ChatInputField"),
                  ("draft", "ChatInputField"), ("byid", "XTextEdit")):
    field = type(f"mmui::{kind}", (Field,), {})()
    field.key = key
    field.setObjectName("chat_input_field" if kind == "ChatInputField" or key == "byid" else "search")
    field.setReadOnly(key == "locked")
    field.setPlaceholderText(key)
    if key == "selected":
        field.setPlainText("VoXnip")
    if key == "draft":
        field.setPlainText("Saved draft")
    fields[key] = field
    layout.addWidget(field)
commands = Queue()
samples = []
Thread(target=read_commands, daemon=True).start()
timer = QTimer()
timer.timeout.connect(respond)
timer.start(15)
window.show()
print("pid:" + str(os.getpid()), flush=True)
app.exec()
