# What a session runs against: HOSTLINK.EXE under Wine on a private display, any command on a pty, or a TCP socket.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

"""A target gives the runner a byte stream to the helper (`start`), takes it away (`stop`) and does what a session asks of the guest (`action`).

Every process a target starts is stopped by its own PID (Xvfb, the helper). The one `wineserver -k` is aimed at the target's own WINEPREFIX,
which only this tool uses, and is the only way to end the Wine services that prefix started.
"""

import os
import select
import signal
import socket
import subprocess
import time
import tty


class Transport:
	"""A readable and writable byte stream."""

	def __init__(self, read_fd, write_fd=None, sock=None):
		self.read_fd = read_fd
		self.write_fd = read_fd if write_fd is None else write_fd
		self.sock = sock

	def write(self, data):
		view = memoryview(data)
		while view:
			if self.sock:
				n = self.sock.send(view)
			else:
				_, writable, _ = select.select([], [self.write_fd], [], 5)
				if not writable:
					raise TimeoutError("the helper's port is not taking bytes")
				n = os.write(self.write_fd, view)
			view = view[n:]

	def read(self, timeout):
		"""Bytes that arrive within `timeout` seconds (empty when none); raises EOFError when the stream ended."""
		ready, _, _ = select.select([self.sock or self.read_fd], [], [], timeout)
		if not ready:
			return b""
		try:
			chunk = self.sock.recv(65536) if self.sock else os.read(self.read_fd, 65536)
		except OSError:
			raise EOFError("the port closed")
		if not chunk:
			raise EOFError("the port closed")
		return chunk


class Target:
	actions = ()

	def start(self):
		raise NotImplementedError

	def stop(self):
		pass

	def action(self, name):
		raise NotImplementedError(name)

	def close(self):
		self.stop()

	def describe(self):
		return type(self).__name__


class WineTarget(Target):
	"""HOSTLINK.EXE under Wine, COM1 mapped to a pty in the prefix's dosdevices, on a private Xvfb display."""

	actions = ("copy-rtf", "restart-helper")

	def __init__(self, exe, prefix, display, clip_exe=None):
		self.exe = os.path.abspath(exe)
		self.clip_exe = os.path.abspath(clip_exe) if clip_exe else None
		self.prefix = os.path.abspath(os.path.expanduser(prefix))
		self.display = display
		self.env = dict(os.environ, DISPLAY=display, WINEPREFIX=self.prefix, WINEDEBUG="-all")
		self.env.pop("WAYLAND_DISPLAY", None)
		self.env.pop("WINEARCH", None)
		self.xvfb = None
		self.helper = None
		self.master = self.slave = None
		self.pids = {}
		if self.clip_exe is None:
			self.actions = ("restart-helper",)

	def describe(self):
		return "HOSTLINK.EXE under %s, display %s, prefix %s" % (self._version(), self.display, self.prefix)

	def _version(self):
		try:
			return subprocess.run(["wine", "--version"], env=self.env, capture_output=True, text=True, timeout=20).stdout.strip()
		except (OSError, subprocess.SubprocessError):
			return "wine"

	def _ensure_display(self):
		if self.xvfb is not None:
			return
		self.xvfb = subprocess.Popen(["Xvfb", self.display, "-screen", "0", "640x480x16"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
		self.pids["Xvfb"] = self.xvfb.pid
		time.sleep(1.0)
		if self.xvfb.poll() is not None:
			raise RuntimeError("Xvfb did not start on %s (is the display taken?)" % self.display)
		os.makedirs(self.prefix, exist_ok=True)
		# Wine rewrites `dosdevices/com*` when its server starts and runs its first `wineboot --init`, so the server is kept running (persistent),
		# initialised here, and only then is the pty linked as COM1.
		subprocess.run(["wineserver", "-p"], env=self.env, timeout=60, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
		subprocess.run(["wineboot", "-i"], env=self.env, timeout=300, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

	def start(self):
		self._ensure_display()
		self.master, self.slave = os.openpty()
		tty.setraw(self.slave)
		link = os.path.join(self.prefix, "dosdevices", "com1")
		if os.path.lexists(link):
			os.remove(link)
		os.symlink(os.ttyname(self.slave), link)
		self.helper = subprocess.Popen(["wine", self.exe], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
		self.pids["helper"] = self.helper.pid
		return Transport(self.master)

	def stop(self):
		if self.helper is not None:
			if self.helper.poll() is None:
				self.helper.terminate()
				try:
					self.helper.wait(5)
				except subprocess.TimeoutExpired:
					self.helper.kill()
					self.helper.wait()
			self.helper = None
		for name in ("master", "slave"):
			fd = getattr(self, name)
			if fd is not None:
				os.close(fd)
				setattr(self, name, None)

	def action(self, name):
		if name == "copy-rtf":
			subprocess.run(["wine", self.clip_exe, "rtf"], env=self.env, timeout=60, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
			return
		raise NotImplementedError(name)

	def close(self):
		self.stop()
		subprocess.run(["wineserver", "-k"], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
		if self.xvfb is not None:
			self.xvfb.terminate()
			try:
				self.xvfb.wait(10)
			except subprocess.TimeoutExpired:
				self.xvfb.kill()
			self.xvfb = None


class CommandTarget(Target):
	"""Any command that speaks the link on its standard input and output, on a pty (a Linux helper, the Rust core's `hostlink-sim`).

	`copy_command` is the bytes that make the helper's test mode copy something to its clipboard, when it has one (`hostlink-sim` reads
	`ESC ! copy-rtf LF` in its input and removes it before the link sees it).
	"""

	def __init__(self, command, copy_command=None):
		self.command = command
		self.copy_command = copy_command
		self.actions = ("restart-helper",) + (("copy-rtf",) if copy_command else ())
		self.pids = {}
		self.master = self.slave = None

	def describe(self):
		return "command %s on a pty" % " ".join(self.command)

	def start(self):
		self.master, self.slave = os.openpty()
		tty.setraw(self.slave)
		self.proc = subprocess.Popen(self.command, stdin=self.slave, stdout=self.slave, stderr=subprocess.DEVNULL, start_new_session=True)
		self.pids["helper"] = self.proc.pid
		self.transport = Transport(self.master)
		return self.transport

	def action(self, name):
		if name == "copy-rtf" and self.copy_command:
			self.transport.write(self.copy_command)
			time.sleep(0.2)
			return
		raise NotImplementedError(name)

	def stop(self):
		if self.proc is not None:
			if self.proc.poll() is None:
				self.proc.send_signal(signal.SIGTERM)
				try:
					self.proc.wait(5)
				except subprocess.TimeoutExpired:
					self.proc.kill()
					self.proc.wait()
			self.proc = None
		for name in ("master", "slave"):
			fd = getattr(self, name)
			if fd is not None:
				os.close(fd)
				setattr(self, name, None)


class SocketTarget(Target):
	"""A helper that listens on a TCP socket (a Linux helper's test mode, DOSBox-X's nullmodem)."""

	def __init__(self, host, port):
		self.address = (host, port)
		self.sock = None

	def describe(self):
		return "socket %s:%d" % self.address

	def start(self):
		self.sock = socket.create_connection(self.address, timeout=10)
		return Transport(self.sock.fileno(), sock=self.sock)

	def stop(self):
		if self.sock is not None:
			self.sock.close()
			self.sock = None
