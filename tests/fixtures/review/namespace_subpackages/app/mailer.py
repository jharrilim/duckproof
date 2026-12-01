import email
from . import handlers
from .handlers import email as email_handler


def parse(raw):
    return email.message_from_string(raw)    # the standard library's email


def notify():
    return email_handler.send("hi"), handlers.email.send("again")
