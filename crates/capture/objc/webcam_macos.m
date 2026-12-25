#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

@interface TriviaCamDelegate : NSObject <AVCaptureVideoDataOutputSampleBufferDelegate>
@property (nonatomic, strong) NSLock *lock;
@property (nonatomic, assign) uint8_t *bgraBuffer;
@property (nonatomic, assign) size_t bgraCapacity;
@property (nonatomic, assign) uint32_t width;
@property (nonatomic, assign) uint32_t height;
@property (nonatomic, assign) uint64_t seq;
@end

@implementation TriviaCamDelegate

- (instancetype)init {
    self = [super init];
    if (self) {
        _lock = [[NSLock alloc] init];
        _bgraBuffer = NULL;
        _bgraCapacity = 0;
        _width = 0;
        _height = 0;
        _seq = 0;
    }
    return self;
}

- (void)dealloc {
    if (_bgraBuffer != NULL) {
        free(_bgraBuffer);
        _bgraBuffer = NULL;
    }
}

- (void)captureOutput:(AVCaptureOutput *)output
didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer
       fromConnection:(AVCaptureConnection *)connection {
    (void)output;
    (void)connection;

    CVImageBufferRef pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer);
    if (!pixelBuffer) {
        return;
    }

    CVPixelBufferLockBaseAddress(pixelBuffer, kCVPixelBufferLock_ReadOnly);
    size_t w = CVPixelBufferGetWidth(pixelBuffer);
    size_t h = CVPixelBufferGetHeight(pixelBuffer);
    size_t bytesPerRow = CVPixelBufferGetBytesPerRow(pixelBuffer);
    uint8_t *src = (uint8_t *)CVPixelBufferGetBaseAddress(pixelBuffer);

    if (src && w > 0 && h > 0) {
        size_t rowBytes = w * 4;
        size_t needed = rowBytes * h;

        [self.lock lock];
        if (needed > self.bgraCapacity) {
            uint8_t *newBuf = (uint8_t *)realloc(self.bgraBuffer, needed);
            if (newBuf) {
                self.bgraBuffer = newBuf;
                self.bgraCapacity = needed;
            }
        }
        if (self.bgraBuffer && needed <= self.bgraCapacity) {
            if (bytesPerRow == rowBytes) {
                memcpy(self.bgraBuffer, src, needed);
            } else {
                for (size_t y = 0; y < h; y++) {
                    memcpy(self.bgraBuffer + y * rowBytes, src + y * bytesPerRow, rowBytes);
                }
            }
            self.width = (uint32_t)w;
            self.height = (uint32_t)h;
            self.seq += 1;
        }
        [self.lock unlock];
    }

    CVPixelBufferUnlockBaseAddress(pixelBuffer, kCVPixelBufferLock_ReadOnly);
}

@end

static AVCaptureSession *gSession = nil;
static TriviaCamDelegate *gDelegate = nil;
static dispatch_queue_t gQueue = nil;
static NSObject *gStateLock = nil;

static void ensureStateLock(void) {
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        gStateLock = [[NSObject alloc] init];
    });
}

static NSArray<AVCaptureDevice *> *discoverCameras(void) {
    NSMutableArray<AVCaptureDeviceType> *types = [NSMutableArray arrayWithObject:AVCaptureDeviceTypeBuiltInWideAngleCamera];
    if (@available(macOS 14.0, *)) {
        [types addObject:AVCaptureDeviceTypeExternal];
        id continuityFlag = NSBundle.mainBundle.infoDictionary[@"NSCameraUseContinuityCameraDeviceType"];
        if ([continuityFlag respondsToSelector:@selector(boolValue)] && [continuityFlag boolValue]) {
            [types addObject:AVCaptureDeviceTypeContinuityCamera];
        }
    } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        [types addObject:AVCaptureDeviceTypeExternalUnknown];
#pragma clang diagnostic pop
    }
    AVCaptureDeviceDiscoverySession *session =
        [AVCaptureDeviceDiscoverySession discoverySessionWithDeviceTypes:types
                                                               mediaType:AVMediaTypeVideo
                                                                position:AVCaptureDevicePositionUnspecified];
    return session.devices ?: @[];
}

int32_t trivia_cam_permission_status(void) {
    AVAuthorizationStatus st = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
    if (st == AVAuthorizationStatusAuthorized) {
        return 2;
    } else if (st == AVAuthorizationStatusDenied || st == AVAuthorizationStatusRestricted) {
        return 1;
    }
    return 0;
}

void trivia_cam_request_permission(void) {
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
        (void)granted;
    }];
}

char *trivia_cam_list_json(void) {
    @autoreleasepool {
        NSArray<AVCaptureDevice *> *devices = discoverCameras();
        NSMutableArray *items = [NSMutableArray arrayWithCapacity:devices.count];
        for (AVCaptureDevice *dev in devices) {
            [items addObject:@{
                @"id": dev.uniqueID ?: @"",
                @"name": dev.localizedName ?: @"Camera",
            }];
        }
        NSError *err = nil;
        NSData *jsonData = [NSJSONSerialization dataWithJSONObject:items options:0 error:&err];
        if (!jsonData || err) {
            return strdup("[]");
        }
        NSString *jsonStr = [[NSString alloc] initWithData:jsonData encoding:NSUTF8StringEncoding];
        if (!jsonStr) {
            return strdup("[]");
        }
        return strdup(jsonStr.UTF8String);
    }
}

void trivia_cam_free_str(char *ptr) {
    if (ptr) {
        free(ptr);
    }
}

void trivia_cam_free_buf(uint8_t *ptr) {
    if (ptr) {
        free(ptr);
    }
}

void trivia_cam_stop(void) {
    ensureStateLock();
    @synchronized (gStateLock) {
        if (gSession) {
            if ([gSession isRunning]) {
                [gSession stopRunning];
            }
            gSession = nil;
        }
        gDelegate = nil;
    }
}

int32_t trivia_cam_start(const char *device_id) {
    @autoreleasepool {
        ensureStateLock();
        if (trivia_cam_permission_status() == 1) {
            return -2; // Denied
        }
        trivia_cam_stop();

        NSArray<AVCaptureDevice *> *devices = discoverCameras();
        if (devices.count == 0) {
            return -1; // No camera
        }

        AVCaptureDevice *selected = devices.firstObject;
        if (device_id && device_id[0] != '\0') {
            NSString *wanted = [NSString stringWithUTF8String:device_id];
            for (AVCaptureDevice *d in devices) {
                if ([d.uniqueID isEqualToString:wanted]) {
                    selected = d;
                    break;
                }
            }
        }

        NSError *err = nil;
        AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:selected error:&err];
        if (!input || err) {
            return -3;
        }

        AVCaptureSession *session = [[AVCaptureSession alloc] init];
        [session beginConfiguration];
        if ([session canSetSessionPreset:AVCaptureSessionPreset1280x720]) {
            session.sessionPreset = AVCaptureSessionPreset1280x720;
        } else if ([session canSetSessionPreset:AVCaptureSessionPreset640x480]) {
            session.sessionPreset = AVCaptureSessionPreset640x480;
        }

        if (![session canAddInput:input]) {
            [session commitConfiguration];
            return -4;
        }
        [session addInput:input];

        AVCaptureVideoDataOutput *output = [[AVCaptureVideoDataOutput alloc] init];
        output.videoSettings = @{
            (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)
        };
        output.alwaysDiscardsLateVideoFrames = YES;

        TriviaCamDelegate *delegate = [[TriviaCamDelegate alloc] init];
        if (!gQueue) {
            gQueue = dispatch_queue_create("com.trivialive.webcam", DISPATCH_QUEUE_SERIAL);
        }
        [output setSampleBufferDelegate:delegate queue:gQueue];

        if (![session canAddOutput:output]) {
            [session commitConfiguration];
            return -5;
        }
        [session addOutput:output];
        [session commitConfiguration];

        @synchronized (gStateLock) {
            gSession = session;
            gDelegate = delegate;
        }

        [session startRunning];
        return 0;
    }
}

int32_t trivia_cam_grab_rgba(
    uint64_t last_seq,
    uint8_t **out_ptr,
    uint32_t *out_w,
    uint32_t *out_h,
    uint64_t *out_seq
) {
    ensureStateLock();
    TriviaCamDelegate *delegate = nil;
    @synchronized (gStateLock) {
        delegate = gDelegate;
    }
    if (!delegate) {
        return -1;
    }

    [delegate.lock lock];
    if (!delegate.bgraBuffer || delegate.width == 0 || delegate.height == 0 || delegate.seq == last_seq) {
        [delegate.lock unlock];
        return 0;
    }

    uint32_t w = delegate.width;
    uint32_t h = delegate.height;
    uint64_t seq = delegate.seq;
    size_t count = (size_t)w * (size_t)h * 4;
    uint8_t *rgba = (uint8_t *)malloc(count);
    if (!rgba) {
        [delegate.lock unlock];
        return -2;
    }

    const uint8_t *src = delegate.bgraBuffer;
    for (size_t i = 0; i < count; i += 4) {
        rgba[i]     = src[i + 2]; // R
        rgba[i + 1] = src[i + 1]; // G
        rgba[i + 2] = src[i];     // B
        rgba[i + 3] = 255;        // A
    }
    [delegate.lock unlock];

    *out_ptr = rgba;
    *out_w = w;
    *out_h = h;
    *out_seq = seq;
    return 1;
}
