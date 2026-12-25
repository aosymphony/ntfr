#!/usr/bin/env python3
"""Print a UDP port that is free on the loopback right now (the SNMP
scenario's receiver binds it next). Standard library only."""
import socket

s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
