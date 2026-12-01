# Does not finish in reasonable time: about 20 seconds for 365 lines, and it grows faster than
# the file does (60 layers: 4 seconds; 90: 20 seconds; 120: 66 seconds; 400 layers of the
# one-line form `return layerN(x) or layerN(x)`: past 120 seconds).
# Each function calls the one before it twice. Python runs this file instantly and prints 2.
# Guess: every definition is inferred with its own budget of 100,000 statements
# (DEFINITION_BUDGET in infer.rs), and following two calls per level down to the call-depth limit
# of 16 uses all of it, once per definition; nothing bounds the total, and each statement gets
# dearer as the state grows.
def layer0(x):
    return x
def layer1(x):
    a = layer0(x)
    b = layer0(x)
    return [a, b]
def layer2(x):
    a = layer1(x)
    b = layer1(x)
    return [a, b]
def layer3(x):
    a = layer2(x)
    b = layer2(x)
    return [a, b]
def layer4(x):
    a = layer3(x)
    b = layer3(x)
    return [a, b]
def layer5(x):
    a = layer4(x)
    b = layer4(x)
    return [a, b]
def layer6(x):
    a = layer5(x)
    b = layer5(x)
    return [a, b]
def layer7(x):
    a = layer6(x)
    b = layer6(x)
    return [a, b]
def layer8(x):
    a = layer7(x)
    b = layer7(x)
    return [a, b]
def layer9(x):
    a = layer8(x)
    b = layer8(x)
    return [a, b]
def layer10(x):
    a = layer9(x)
    b = layer9(x)
    return [a, b]
def layer11(x):
    a = layer10(x)
    b = layer10(x)
    return [a, b]
def layer12(x):
    a = layer11(x)
    b = layer11(x)
    return [a, b]
def layer13(x):
    a = layer12(x)
    b = layer12(x)
    return [a, b]
def layer14(x):
    a = layer13(x)
    b = layer13(x)
    return [a, b]
def layer15(x):
    a = layer14(x)
    b = layer14(x)
    return [a, b]
def layer16(x):
    a = layer15(x)
    b = layer15(x)
    return [a, b]
def layer17(x):
    a = layer16(x)
    b = layer16(x)
    return [a, b]
def layer18(x):
    a = layer17(x)
    b = layer17(x)
    return [a, b]
def layer19(x):
    a = layer18(x)
    b = layer18(x)
    return [a, b]
def layer20(x):
    a = layer19(x)
    b = layer19(x)
    return [a, b]
def layer21(x):
    a = layer20(x)
    b = layer20(x)
    return [a, b]
def layer22(x):
    a = layer21(x)
    b = layer21(x)
    return [a, b]
def layer23(x):
    a = layer22(x)
    b = layer22(x)
    return [a, b]
def layer24(x):
    a = layer23(x)
    b = layer23(x)
    return [a, b]
def layer25(x):
    a = layer24(x)
    b = layer24(x)
    return [a, b]
def layer26(x):
    a = layer25(x)
    b = layer25(x)
    return [a, b]
def layer27(x):
    a = layer26(x)
    b = layer26(x)
    return [a, b]
def layer28(x):
    a = layer27(x)
    b = layer27(x)
    return [a, b]
def layer29(x):
    a = layer28(x)
    b = layer28(x)
    return [a, b]
def layer30(x):
    a = layer29(x)
    b = layer29(x)
    return [a, b]
def layer31(x):
    a = layer30(x)
    b = layer30(x)
    return [a, b]
def layer32(x):
    a = layer31(x)
    b = layer31(x)
    return [a, b]
def layer33(x):
    a = layer32(x)
    b = layer32(x)
    return [a, b]
def layer34(x):
    a = layer33(x)
    b = layer33(x)
    return [a, b]
def layer35(x):
    a = layer34(x)
    b = layer34(x)
    return [a, b]
def layer36(x):
    a = layer35(x)
    b = layer35(x)
    return [a, b]
def layer37(x):
    a = layer36(x)
    b = layer36(x)
    return [a, b]
def layer38(x):
    a = layer37(x)
    b = layer37(x)
    return [a, b]
def layer39(x):
    a = layer38(x)
    b = layer38(x)
    return [a, b]
def layer40(x):
    a = layer39(x)
    b = layer39(x)
    return [a, b]
def layer41(x):
    a = layer40(x)
    b = layer40(x)
    return [a, b]
def layer42(x):
    a = layer41(x)
    b = layer41(x)
    return [a, b]
def layer43(x):
    a = layer42(x)
    b = layer42(x)
    return [a, b]
def layer44(x):
    a = layer43(x)
    b = layer43(x)
    return [a, b]
def layer45(x):
    a = layer44(x)
    b = layer44(x)
    return [a, b]
def layer46(x):
    a = layer45(x)
    b = layer45(x)
    return [a, b]
def layer47(x):
    a = layer46(x)
    b = layer46(x)
    return [a, b]
def layer48(x):
    a = layer47(x)
    b = layer47(x)
    return [a, b]
def layer49(x):
    a = layer48(x)
    b = layer48(x)
    return [a, b]
def layer50(x):
    a = layer49(x)
    b = layer49(x)
    return [a, b]
def layer51(x):
    a = layer50(x)
    b = layer50(x)
    return [a, b]
def layer52(x):
    a = layer51(x)
    b = layer51(x)
    return [a, b]
def layer53(x):
    a = layer52(x)
    b = layer52(x)
    return [a, b]
def layer54(x):
    a = layer53(x)
    b = layer53(x)
    return [a, b]
def layer55(x):
    a = layer54(x)
    b = layer54(x)
    return [a, b]
def layer56(x):
    a = layer55(x)
    b = layer55(x)
    return [a, b]
def layer57(x):
    a = layer56(x)
    b = layer56(x)
    return [a, b]
def layer58(x):
    a = layer57(x)
    b = layer57(x)
    return [a, b]
def layer59(x):
    a = layer58(x)
    b = layer58(x)
    return [a, b]
def layer60(x):
    a = layer59(x)
    b = layer59(x)
    return [a, b]
def layer61(x):
    a = layer60(x)
    b = layer60(x)
    return [a, b]
def layer62(x):
    a = layer61(x)
    b = layer61(x)
    return [a, b]
def layer63(x):
    a = layer62(x)
    b = layer62(x)
    return [a, b]
def layer64(x):
    a = layer63(x)
    b = layer63(x)
    return [a, b]
def layer65(x):
    a = layer64(x)
    b = layer64(x)
    return [a, b]
def layer66(x):
    a = layer65(x)
    b = layer65(x)
    return [a, b]
def layer67(x):
    a = layer66(x)
    b = layer66(x)
    return [a, b]
def layer68(x):
    a = layer67(x)
    b = layer67(x)
    return [a, b]
def layer69(x):
    a = layer68(x)
    b = layer68(x)
    return [a, b]
def layer70(x):
    a = layer69(x)
    b = layer69(x)
    return [a, b]
def layer71(x):
    a = layer70(x)
    b = layer70(x)
    return [a, b]
def layer72(x):
    a = layer71(x)
    b = layer71(x)
    return [a, b]
def layer73(x):
    a = layer72(x)
    b = layer72(x)
    return [a, b]
def layer74(x):
    a = layer73(x)
    b = layer73(x)
    return [a, b]
def layer75(x):
    a = layer74(x)
    b = layer74(x)
    return [a, b]
def layer76(x):
    a = layer75(x)
    b = layer75(x)
    return [a, b]
def layer77(x):
    a = layer76(x)
    b = layer76(x)
    return [a, b]
def layer78(x):
    a = layer77(x)
    b = layer77(x)
    return [a, b]
def layer79(x):
    a = layer78(x)
    b = layer78(x)
    return [a, b]
def layer80(x):
    a = layer79(x)
    b = layer79(x)
    return [a, b]
def layer81(x):
    a = layer80(x)
    b = layer80(x)
    return [a, b]
def layer82(x):
    a = layer81(x)
    b = layer81(x)
    return [a, b]
def layer83(x):
    a = layer82(x)
    b = layer82(x)
    return [a, b]
def layer84(x):
    a = layer83(x)
    b = layer83(x)
    return [a, b]
def layer85(x):
    a = layer84(x)
    b = layer84(x)
    return [a, b]
def layer86(x):
    a = layer85(x)
    b = layer85(x)
    return [a, b]
def layer87(x):
    a = layer86(x)
    b = layer86(x)
    return [a, b]
def layer88(x):
    a = layer87(x)
    b = layer87(x)
    return [a, b]
def layer89(x):
    a = layer88(x)
    b = layer88(x)
    return [a, b]
print(len(layer10(1)))
