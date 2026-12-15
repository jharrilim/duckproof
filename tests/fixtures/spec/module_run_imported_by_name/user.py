# Uses the storage, as Django's database creation uses the serializers: what `loader.py` did
# where it ran is done again here.
import loader

uses = loader.storage
